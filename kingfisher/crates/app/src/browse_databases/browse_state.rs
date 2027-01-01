//! Window-independent state of the database catalogue page.

use std::path::{Path, PathBuf};

use super::describe_databases::{DatabaseEntry, DatabaseLabels, DatabaseName, DatabaseRename};
use super::error::ManageDatabasesError;

mod edit_database_names;
mod inspect_database_entries;

/// A pending confirmation before removing a database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveQuestion {
    /// Database that would be removed.
    pub path: PathBuf,
    /// Shown title in the question.
    pub title: String,
}

/// The pending rename form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameQuestion {
    /// Existing database path.
    pub from: PathBuf,
    /// The names as edited so far.
    pub labels: DatabaseLabels,
}

/// An inspection job for one listed database file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseInspection {
    /// List generation that asked for the inspection.
    pub generation: u64,
    /// Database file to inspect.
    pub path: PathBuf,
}

/// A start job for removing one database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseRemoveJob {
    /// Job number for rejecting late results.
    pub id: u64,
    /// Database file to remove.
    pub path: PathBuf,
}

/// A start job for renaming one database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseRenameJob {
    /// Job number for rejecting late results.
    pub id: u64,
    /// Rename paths.
    pub rename: DatabaseRename,
}

/// Everything the database page shows from the catalogue flow.
#[derive(Clone, Debug)]
pub struct ManageDatabasesState {
    folder: PathBuf,
    entries: Vec<DatabaseEntry>,
    selected: Option<PathBuf>,
    loading: bool,
    error: Option<ManageDatabasesError>,
    generation: u64,
    stale: bool,
    remove_question: Option<RemoveQuestion>,
    rename_question: Option<RenameQuestion>,
    rename_problem: Option<ManageDatabasesError>,
    operation_id: u64,
    active_operation: Option<u64>,
}

impl ManageDatabasesState {
    /// Creates an empty catalogue for `folder`.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            entries: Vec::new(),
            selected: None,
            loading: false,
            error: None,
            generation: 0,
            stale: true,
            remove_question: None,
            rename_question: None,
            rename_problem: None,
            operation_id: 0,
            active_operation: None,
        }
    }

    /// Folder containing the databases.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Listed databases.
    pub fn entries(&self) -> &[DatabaseEntry] {
        &self.entries
    }

    /// The title of the database at `path`, or its file name while it is not listed.
    pub fn title_of(&self, path: &Path) -> String {
        let listed = self.entries.iter().find(|entry| entry.path == path);
        listed.map_or_else(
            || {
                let name = path.file_stem().unwrap_or_default();
                name.to_string_lossy().into_owned()
            },
            DatabaseEntry::title,
        )
    }

    /// Selected database path.
    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_deref()
    }

    /// Selected entry.
    pub fn selected_entry(&self) -> Option<&DatabaseEntry> {
        let selected = self.selected.as_deref()?;
        self.entries.iter().find(|entry| entry.path == selected)
    }

    /// Whether the list is refreshing.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Last catalogue error.
    pub fn error(&self) -> Option<&ManageDatabasesError> {
        self.error.as_ref()
    }

    /// Whether the list is older than the folder content.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Pending removal confirmation.
    pub fn remove_question(&self) -> Option<&RemoveQuestion> {
        self.remove_question.as_ref()
    }

    /// Pending rename form.
    pub fn rename_question(&self) -> Option<&RenameQuestion> {
        self.rename_question.as_ref()
    }

    /// Last rename name validation problem.
    pub fn rename_problem(&self) -> Option<&ManageDatabasesError> {
        self.rename_problem.as_ref()
    }

    /// Selects a database by path.
    pub fn select(&mut self, path: &Path) -> bool {
        if self.entries.iter().any(|entry| entry.path == path) {
            self.selected = Some(path.to_path_buf());
            true
        } else {
            false
        }
    }

    /// Selects a database that the next listing will show.
    pub fn select_new(&mut self, path: PathBuf) {
        self.selected = Some(path);
    }

    /// Clears the current selection.
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// Begins refreshing the list, dropping old results from newer updates.
    pub fn begin_list(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.loading = true;
        self.error = None;
        self.generation
    }

    /// Marks the list stale without clearing it.
    pub fn mark_stale(&mut self) {
        self.stale = true;
    }

    /// Clears the last catalogue error.
    pub fn dismiss_error(&mut self) {
        self.error = None;
    }
}

fn path_from_name(question: &RenameQuestion, name: &str) -> Result<PathBuf, ManageDatabasesError> {
    let name = DatabaseName::new(name)?;
    let mut folder = question.from.clone();
    folder.pop();
    Ok(name.path_in(&folder))
}

#[cfg(test)]
mod tests;
