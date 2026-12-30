//! Files page flow state: current folder, ordered list jobs and folder choice.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{BrowseError, FileEntry, FileShelf};
use crate::remember_choice::{Next, SaveInOrder, Write};

/// Current root folder, its shelf and the freshness of listing and folder jobs.
pub struct FilesSession {
    shelf: Arc<dyn FileShelf>,
    root: PathBuf,
    default_root: PathBuf,
    next_job: u64,
    list_job: Option<u64>,
    folder_job: Option<u64>,
    save: SaveInOrder<PathBuf>,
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
        result: Result<Result<(PathBuf, Arc<dyn FileShelf>), BrowseError>, E>,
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

    /// Whether no root write is running or waiting.
    pub fn save_settled(&self) -> bool {
        self.save.is_settled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse_files::{
        EntryPath, FileKind, GameCounter, MoveEntry, NewFile, NewFolder, ROOT_KEY, RenameEntry,
        load_root, save_root,
    };
    use crate::remember_choice::ChoiceStore;

    #[derive(Default)]
    struct StubShelf;

    impl FileShelf for StubShelf {
        fn list(&self) -> Result<Vec<FileEntry>, BrowseError> {
            Ok(Vec::new())
        }

        fn count_games(&self, _p: &EntryPath, _c: GameCounter) -> Result<u64, BrowseError> {
            Ok(0)
        }

        fn create_file(&self, _r: &NewFile) -> Result<EntryPath, BrowseError> {
            Ok(EntryPath::root())
        }

        fn create_folder(&self, _r: &NewFolder) -> Result<EntryPath, BrowseError> {
            Ok(EntryPath::root())
        }

        fn rename(&self, _r: &RenameEntry) -> Result<EntryPath, BrowseError> {
            Ok(EntryPath::root())
        }

        fn move_entry(&self, _r: &MoveEntry) -> Result<EntryPath, BrowseError> {
            Ok(EntryPath::root())
        }

        fn duplicate(&self, p: &EntryPath) -> Result<EntryPath, BrowseError> {
            Ok(p.clone())
        }

        fn delete(&self, _p: &EntryPath) -> Result<(), BrowseError> {
            Ok(())
        }

        fn set_kind(&self, _p: &EntryPath, _k: FileKind) -> Result<(), BrowseError> {
            Ok(())
        }
    }

    fn shelf() -> Arc<dyn FileShelf> {
        Arc::new(StubShelf)
    }

    #[test]
    fn newer_listing_and_folder_choice_drop_late_results() {
        let mut files = FilesSession::new(
            shelf(),
            PathBuf::from("/remembered"),
            PathBuf::from("/default"),
        );
        assert_eq!(files.root(), Path::new("/remembered"));
        assert_eq!(files.default_root(), Path::new("/default"));
        let first = files.begin_list();
        let second = files.begin_list();
        assert!(files.finish_list::<()>(first, Ok(Ok(Vec::new()))).is_none());
        assert!(
            files
                .finish_list::<()>(second, Ok(Ok(Vec::new())))
                .is_some()
        );
        let old = files.begin_folder();
        let new = files.begin_folder();
        assert!(files.cancel_folder(old) == false);
        assert!(!files.is_current_folder(old));
        assert!(files.is_current_folder(new));
        let switched = files
            .finish_folder::<()>(new, Ok(Ok((PathBuf::from("/new"), shelf()))))
            .expect("current")
            .expect("ok")
            .expect("path");
        assert_eq!(switched, PathBuf::from("/new"));
        assert_eq!(files.root(), Path::new("/new"));
        assert!(!files.is_current_folder(new));
        assert!(
            files
                .finish_folder::<()>(new, Ok(Ok((PathBuf::from("/late"), shelf()))))
                .is_none()
        );
        assert_eq!(files.root(), Path::new("/new"));
    }

    #[test]
    fn current_folder_errors_and_cancels_are_reported_once() {
        let mut files =
            FilesSession::new(shelf(), PathBuf::from("/old"), PathBuf::from("/default"));
        let job = files.begin_folder();
        let error = files
            .finish_folder::<()>(job, Ok(Err(BrowseError::PermissionDenied)))
            .expect("current")
            .expect("outer ok")
            .expect_err("inner error");
        assert_eq!(error, BrowseError::PermissionDenied);
        assert_eq!(files.root(), Path::new("/old"));
        let job = files.begin_folder();
        assert!(files.cancel_folder(job));
        assert!(!files.cancel_folder(job));
    }

    #[test]
    fn chosen_root_round_trips_and_invalid_values_fall_back() {
        let store = crate::remember_choice::MemoryStore::new();
        let (root, replaced) = load_root(&store);
        assert_eq!(root, None);
        assert!(!replaced);
        save_root(&store, Path::new("/games/chosen")).unwrap();
        let (root, replaced) = load_root(&store);
        assert_eq!(root, Some(PathBuf::from("/games/chosen")));
        assert!(!replaced);
        assert!(matches!(
            save_root(&store, Path::new("")),
            Err(crate::remember_choice::StoreError::Invalid)
        ));
        store.write(ROOT_KEY, r#""""#).unwrap();
        let (root, replaced) = load_root(&store);
        assert_eq!(root, None);
        assert!(replaced);
    }
}
