//! Window-independent state of the database management page.

use std::path::{Path, PathBuf};

use crate::create_database::CreateDatabaseState;
use crate::export_games::ExportGamesState;
use crate::import_games::ImportGamesState;

use super::describe_databases::DatabaseEntry;
use super::error::ManageDatabasesError;
use super::port::DatabaseRename;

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
    /// Current file name with extension.
    pub name: String,
}

/// Everything the database management page shows.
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
    create: CreateDatabaseState,
    import: ImportGamesState,
    export: ExportGamesState,
}

impl ManageDatabasesState {
    /// Creates an empty page for `folder`.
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
            create: CreateDatabaseState::new(),
            import: ImportGamesState::new(),
            export: ExportGamesState::new(),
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

    /// Last list or operation error.
    pub fn error(&self) -> Option<&ManageDatabasesError> {
        self.error.as_ref()
    }

    /// Whether the list is older than the folder content.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Current list generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Pending removal confirmation.
    pub fn remove_question(&self) -> Option<&RemoveQuestion> {
        self.remove_question.as_ref()
    }

    /// Pending rename form.
    pub fn rename_question(&self) -> Option<&RenameQuestion> {
        self.rename_question.as_ref()
    }

    /// Opens the rename form for a listed database.
    pub fn ask_rename(&mut self, path: &Path) -> bool {
        let Some(entry) = self.entries.iter().find(|entry| entry.path == path) else {
            return false;
        };
        let name = entry
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.rename_question = Some(RenameQuestion {
            from: entry.path.clone(),
            name,
        });
        true
    }

    /// Edits the proposed file name.
    pub fn edit_rename(&mut self, name: String) {
        if let Some(question) = self.rename_question.as_mut() {
            question.name = name;
        }
    }

    /// Cancels the rename form.
    pub fn cancel_rename(&mut self) {
        self.rename_question = None;
    }

    /// Confirms the rename form and returns the filesystem rename.
    pub fn confirm_rename(&mut self) -> Option<DatabaseRename> {
        let question = self.rename_question.take()?;
        let name = question.name.trim();
        if name.is_empty() || name.contains(['/', '\\']) {
            self.rename_question = Some(question);
            return None;
        }
        let mut to = question.from.clone();
        to.set_file_name(name);
        Some(DatabaseRename {
            from: question.from,
            to,
        })
    }

    /// Create form state.
    pub fn create(&self) -> &CreateDatabaseState {
        &self.create
    }

    /// Mutable create form state.
    pub fn create_mut(&mut self) -> &mut CreateDatabaseState {
        &mut self.create
    }

    /// Active import state.
    pub fn import(&self) -> &ImportGamesState {
        &self.import
    }

    /// Mutable import state.
    pub fn import_mut(&mut self) -> &mut ImportGamesState {
        &mut self.import
    }

    /// Active export state.
    pub fn export(&self) -> &ExportGamesState {
        &self.export
    }

    /// Mutable export state.
    pub fn export_mut(&mut self) -> &mut ExportGamesState {
        &mut self.export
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

    /// Applies a list result for `generation`.
    pub fn finish_list(
        &mut self,
        generation: u64,
        result: Result<Vec<DatabaseEntry>, ManageDatabasesError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        match result {
            Ok(entries) => {
                self.entries = entries;
                self.stale = false;
                self.error = None;
                if let Some(selected) = self.selected.as_deref()
                    && !self.entries.iter().any(|entry| entry.path == selected)
                {
                    self.selected = None;
                }
            }
            Err(error) => {
                self.error = Some(error);
                self.stale = true;
            }
        }
        true
    }

    /// Marks the list stale without clearing it.
    pub fn mark_stale(&mut self) {
        self.stale = true;
    }

    /// Asks for confirmation before removing a database.
    pub fn ask_remove(&mut self, path: &Path) -> bool {
        let Some(entry) = self.entries.iter().find(|entry| entry.path == path) else {
            return false;
        };
        self.remove_question = Some(RemoveQuestion {
            path: entry.path.clone(),
            title: title_of(entry),
        });
        true
    }

    /// Cancels the removal confirmation.
    pub fn cancel_remove(&mut self) {
        self.remove_question = None;
    }

    /// Confirms removal and returns the path to remove.
    pub fn confirm_remove(&mut self) -> Option<PathBuf> {
        self.remove_question.take().map(|question| question.path)
    }

    /// Applies a completed rename or removal to the visible list.
    pub fn finish_operation(&mut self, result: Result<(), ManageDatabasesError>) {
        match result {
            Ok(()) => {
                self.error = None;
                self.stale = true;
                if let Some(question) = self.remove_question.take()
                    && self.selected.as_deref() == Some(question.path.as_path())
                {
                    self.selected = None;
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Applies a completed rename to the visible list and selection.
    pub fn finish_rename(
        &mut self,
        from: &Path,
        to: &Path,
        result: Result<(), ManageDatabasesError>,
    ) {
        match result {
            Ok(()) => {
                self.error = None;
                self.stale = true;
                rename_entry(&mut self.entries, from, to);
                if self.selected.as_deref() == Some(from) {
                    self.selected = Some(to.to_path_buf());
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Clears the last error.
    pub fn dismiss_error(&mut self) {
        self.error = None;
    }
}

fn rename_entry(entries: &mut [DatabaseEntry], from: &Path, to: &Path) {
    let Some(entry) = entries.iter_mut().find(|entry| entry.path == from) else {
        return;
    };
    entry.path = to.to_path_buf();
    if entry.title.is_empty() {
        entry.title = title_from_path(to);
    }
}

fn title_of(entry: &DatabaseEntry) -> String {
    if entry.title.trim().is_empty() {
        title_from_path(&entry.path)
    } else {
        entry.title.clone()
    }
}

fn title_from_path(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
#[allow(
    clippy::cognitive_complexity,
    reason = "state tests walk through dialog transitions"
)]
mod tests {
    use super::*;

    fn entry(path: &str, title: &str) -> DatabaseEntry {
        DatabaseEntry {
            path: PathBuf::from(path),
            title: title.into(),
            description: String::new(),
            bytes: 100,
            games: 3,
            players: 2,
            first_year: Some(2024),
            last_year: Some(2024),
        }
    }

    #[test]
    fn list_refreshes_drop_stale_results_and_keep_selection_when_present() {
        let mut state = ManageDatabasesState::new(PathBuf::from("/tmp"));
        let old = state.begin_list();
        let new = state.begin_list();
        assert_ne!(old, new);
        assert!(!state.finish_list(old, Ok(vec![entry("/tmp/a.duckdb", "A")])));
        assert_eq!(state.entries().len(), 0);
        assert!(state.finish_list(new, Ok(vec![entry("/tmp/a.duckdb", "A")])));
        assert!(!state.is_stale());
        assert!(state.select(Path::new("/tmp/a.duckdb")));
        let next = state.begin_list();
        assert!(state.finish_list(next, Ok(vec![])));
        assert_eq!(state.selected(), None);
    }

    #[test]
    fn rename_form_validates_names_and_cancels() {
        let mut state = ManageDatabasesState::new(PathBuf::from("/tmp"));
        let generation = state.begin_list();
        state.finish_list(generation, Ok(vec![entry("/tmp/a.duckdb", "A")]));
        assert!(!state.ask_rename(Path::new("/tmp/missing.duckdb")));
        assert!(state.ask_rename(Path::new("/tmp/a.duckdb")));
        assert_eq!(
            state
                .rename_question()
                .map(|question| question.name.as_str()),
            Some("a.duckdb")
        );
        state.edit_rename("  ".into());
        assert_eq!(state.confirm_rename(), None);
        assert!(state.rename_question().is_some());
        state.edit_rename("bad/name.duckdb".into());
        assert_eq!(state.confirm_rename(), None);
        state.edit_rename("b.duckdb".into());
        let rename = state.confirm_rename().expect("rename");
        assert_eq!(rename.from, PathBuf::from("/tmp/a.duckdb"));
        assert_eq!(rename.to, PathBuf::from("/tmp/b.duckdb"));
        assert!(state.rename_question().is_none());
        assert!(state.ask_rename(Path::new("/tmp/a.duckdb")));
        state.cancel_rename();
        assert!(state.rename_question().is_none());
    }

    #[test]
    fn remove_asks_then_confirms_or_cancels_and_rename_tracks_selection() {
        let mut state = ManageDatabasesState::new(PathBuf::from("/tmp"));
        let generation = state.begin_list();
        state.finish_list(generation, Ok(vec![entry("/tmp/a.duckdb", "")]));
        assert!(!state.ask_remove(Path::new("/tmp/missing.duckdb")));
        assert!(state.ask_remove(Path::new("/tmp/a.duckdb")));
        assert_eq!(
            state
                .remove_question()
                .map(|question| question.title.as_str()),
            Some("a")
        );
        state.cancel_remove();
        assert_eq!(state.confirm_remove(), None);
        assert!(state.ask_remove(Path::new("/tmp/a.duckdb")));
        assert_eq!(state.confirm_remove(), Some(PathBuf::from("/tmp/a.duckdb")));
        state.select(Path::new("/tmp/a.duckdb"));
        state.finish_rename(
            Path::new("/tmp/a.duckdb"),
            Path::new("/tmp/b.duckdb"),
            Ok(()),
        );
        assert!(state.is_stale());
        assert_eq!(state.selected(), Some(Path::new("/tmp/b.duckdb")));
        state.finish_operation(Ok(()));
        assert!(state.error().is_none());
    }
}
