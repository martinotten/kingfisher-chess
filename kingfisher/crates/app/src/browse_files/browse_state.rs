//! Files page flow state: current folder, ordered list jobs and folder choice.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{BrowseError, EntryPath, FileEntry, FileShelf};
use crate::remember_choice::{Next, SaveInOrder, Write};

/// One file change requested on the Files page that may wait for saves to end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileChange {
    /// Rename a file or folder below `root`.
    Rename {
        /// Root folder the relative path belongs to.
        root: PathBuf,
        /// Relative path of the entry.
        path: EntryPath,
        /// Validated new name.
        name: String,
        /// Whether the entry is a folder.
        folder: bool,
    },
    /// Remove a file or folder below `root`.
    Remove {
        /// Root folder the relative path belongs to.
        root: PathBuf,
        /// Relative path of the entry.
        path: EntryPath,
    },
}

impl FileChange {
    /// Absolute path of the file or folder being changed.
    pub fn source(&self) -> PathBuf {
        self.root().join(self.path().as_path())
    }

    /// Root folder the change applies to.
    pub fn root(&self) -> &Path {
        match self {
            Self::Rename { root, .. } | Self::Remove { root, .. } => root,
        }
    }

    /// Relative path of the affected entry.
    pub fn path(&self) -> &EntryPath {
        match self {
            Self::Rename { path, .. } | Self::Remove { path, .. } => path,
        }
    }
}

type FolderChoice = Result<(PathBuf, Arc<dyn FileShelf>), BrowseError>;

/// Current root folder, its shelf and the freshness of listing and folder jobs.
pub struct FilesSession {
    shelf: Arc<dyn FileShelf>,
    root: PathBuf,
    default_root: PathBuf,
    next_job: u64,
    list_job: Option<u64>,
    folder_job: Option<u64>,
    save: SaveInOrder<PathBuf>,
    changes: VecDeque<FileChange>,
    running_change: Option<FileChange>,
    active_saves: HashMap<PathBuf, usize>,
}

impl FilesSession {
    /// Creates a session at `root`; `default_root` is used when the chosen folder is gone.
    pub fn new(shelf: Arc<dyn FileShelf>, root: PathBuf, default_root: PathBuf) -> Self {
        Self {
            shelf,
            root,
            default_root,
            next_job: 0,
            list_job: None,
            folder_job: None,
            save: SaveInOrder::new(),
            changes: VecDeque::new(),
            running_change: None,
            active_saves: HashMap::new(),
        }
    }

    /// The shelf of the current root.
    pub fn shelf(&self) -> Arc<dyn FileShelf> {
        Arc::clone(&self.shelf)
    }

    /// The folder currently shown.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The fallback folder used when the remembered one is unavailable.
    pub fn default_root(&self) -> &Path {
        &self.default_root
    }

    fn next_job(&mut self) -> u64 {
        self.next_job = self.next_job.saturating_add(1);
        self.next_job
    }

    /// Starts a listing job, invalidating every older listing.
    pub fn begin_list(&mut self) -> u64 {
        let job = self.next_job();
        self.list_job = Some(job);
        job
    }

    /// Whether `job` is still the newest listing request.
    pub fn is_current_list(&self, job: u64) -> bool {
        self.list_job == Some(job)
    }

    /// Accepts a listing result only when no newer listing superseded it.
    pub fn finish_list<E>(
        &mut self,
        job: u64,
        result: Result<Result<Vec<FileEntry>, BrowseError>, E>,
    ) -> Option<Result<Result<Vec<FileEntry>, BrowseError>, E>> {
        if !self.is_current_list(job) {
            return None;
        }
        self.list_job = None;
        Some(result)
    }

    /// Starts a folder choice, invalidating older listings and choices.
    pub fn begin_folder(&mut self) -> u64 {
        let job = self.next_job();
        self.folder_job = Some(job);
        self.list_job = None;
        job
    }

    /// Whether `job` is still the newest folder choice.
    pub fn is_current_folder(&self, job: u64) -> bool {
        self.folder_job == Some(job)
    }

    /// Finishes a folder choice when it is still current and switches the root.
    pub fn finish_folder<E>(
        &mut self,
        job: u64,
        result: Result<FolderChoice, E>,
    ) -> Option<Result<Result<PathBuf, BrowseError>, E>> {
        if !self.is_current_folder(job) {
            return None;
        }
        self.folder_job = None;
        Some(match result {
            Ok(Ok((root, shelf))) => {
                self.root = root.clone();
                self.shelf = shelf;
                Ok(Ok(root))
            }
            Ok(Err(error)) => Ok(Err(error)),
            Err(failure) => Err(failure),
        })
    }

    /// Cancels a folder choice before opening a shelf; stale choices are ignored.
    pub fn cancel_folder(&mut self, job: u64) -> bool {
        if !self.is_current_folder(job) {
            return false;
        }
        self.folder_job = None;
        true
    }

    /// Queues the current root for ordered storage.
    pub fn request_root_save(&mut self) -> Option<Write<PathBuf>> {
        let root = self.root.clone();
        self.save.save(root)
    }

    /// Ends one root write and returns the next waiting write.
    pub fn save_finished(&mut self, succeeded: bool) -> Next<PathBuf> {
        self.save.finished(succeeded)
    }

    /// Retries a failed root write.
    pub fn retry_save(&mut self) -> Option<Write<PathBuf>> {
        self.save.retry()
    }

    /// Retries a failed root write once during closing.
    pub fn retry_save_for_close(&mut self) -> Option<Write<PathBuf>> {
        self.save.retry_for_close()
    }

    /// Whether no root write is running or waiting.
    pub fn save_settled(&self) -> bool {
        self.save.is_settled()
    }

    /// Queues a rename or remove to run in request order.
    pub fn queue_change(&mut self, change: FileChange) {
        self.changes.push_back(change);
    }

    /// The next queued change without removing it.
    pub fn next_change(&self) -> Option<&FileChange> {
        self.changes.front()
    }

    /// Removes the next queued change when no save below it and no other change runs.
    pub fn start_change(&mut self) -> Option<FileChange> {
        if self.running_change.is_some() {
            return None;
        }
        let change = self.changes.front()?;
        let source = change.source();
        if self
            .active_saves
            .keys()
            .any(|path| path.starts_with(&source))
        {
            return None;
        }
        let change = self.changes.pop_front()?;
        self.running_change = Some(change.clone());
        Some(change)
    }

    /// Ends the running change so queued changes and waiting saves can continue.
    pub fn finish_change(&mut self) {
        self.running_change = None;
    }

    /// Whether a rename or remove job is currently running.
    pub fn change_running(&self) -> bool {
        self.running_change.is_some()
    }

    /// Whether every change job has ended and none waits.
    pub fn changes_settled(&self) -> bool {
        self.running_change.is_none() && self.changes.is_empty()
    }

    /// Marks that a save job writes `path` until [`Self::finish_save_path`] is called.
    pub fn begin_save(&mut self, path: &Path) {
        *self.active_saves.entry(path.to_path_buf()).or_insert(0) += 1;
    }

    /// Releases one active save job for `path`.
    pub fn finish_save_path(&mut self, path: &Path) {
        if let Some(count) = self.active_saves.get_mut(path) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.active_saves.remove(path);
            }
        }
    }

    /// Whether a running or queued change waits for or modifies `path`.
    pub fn save_blocked(&self, path: &Path) -> bool {
        let covered = |change: &FileChange| path.starts_with(change.source());
        self.running_change.as_ref().is_some_and(covered) || self.changes.iter().any(covered)
    }
}
