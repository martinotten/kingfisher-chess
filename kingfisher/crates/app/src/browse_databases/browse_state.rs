//! Window-independent state of the database browsing page.

use std::path::{Path, PathBuf};

use super::describe_databases::DatabaseEntry;
use super::port::DatabaseRename;

mod edit_database_states;

pub use self::edit_database_states::{
    DatabaseCreateState, DatabaseExportState, DatabaseImportState,
};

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

/// Everything the database browsing page shows.
#[derive(Clone, Debug)]
pub struct ManageDatabasesState {
    folder: PathBuf,
    entries: Vec<DatabaseEntry>,
    selected: Option<PathBuf>,
    loading: bool,
    error: Option<super::error::ManageDatabasesError>,
    generation: u64,
    stale: bool,
    remove_question: Option<RemoveQuestion>,
    rename_question: Option<RenameQuestion>,
    create: DatabaseCreateState,
    import: DatabaseImportState,
    export: DatabaseExportState,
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
            create: DatabaseCreateState::default(),
            import: DatabaseImportState::default(),
            export: DatabaseExportState::default(),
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
    pub fn error(&self) -> Option<&super::error::ManageDatabasesError> {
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

    /// Create form state.
    pub fn create(&self) -> &DatabaseCreateState {
        &self.create
    }

    /// Mutable create form state.
    pub fn create_mut(&mut self) -> &mut DatabaseCreateState {
        &mut self.create
    }

    /// Active import state.
    pub fn import(&self) -> &DatabaseImportState {
        &self.import
    }

    /// Mutable import state.
    pub fn import_mut(&mut self) -> &mut DatabaseImportState {
        &mut self.import
    }

    /// Active export state.
    pub fn export(&self) -> &DatabaseExportState {
        &self.export
    }

    /// Mutable export state.
    pub fn export_mut(&mut self) -> &mut DatabaseExportState {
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
        result: Result<Vec<DatabaseEntry>, super::error::ManageDatabasesError>,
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
    pub fn finish_operation(&mut self, result: Result<(), super::error::ManageDatabasesError>) {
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
        result: Result<(), super::error::ManageDatabasesError>,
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
    use crate::browse_databases::{
        DatabaseCreateForm, DatabaseCreated, DatabaseDamage, DatabaseDamageKind,
        DatabaseExportProgress, DatabaseExportRequest, DatabaseExportSummary, DatabaseImportPhase,
        DatabaseImportProgress, DatabaseImportRequest, DatabaseImportSummary, OperationError,
    };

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
    fn create_state_drops_stale_generations() {
        let mut create = DatabaseCreateState::default();
        create.edit(DatabaseCreateForm {
            target: PathBuf::from("/tmp/a.duckdb"),
            title: "A".into(),
            description: "D".into(),
        });
        let (old, form) = create.begin();
        assert_eq!(form.target, PathBuf::from("/tmp/a.duckdb"));
        let (new, _) = create.begin();
        assert!(!create.finish(
            old,
            Ok(DatabaseCreated {
                path: PathBuf::from("/tmp/old.duckdb"),
                title: "A".into(),
                description: "D".into(),
            })
        ));
        let created = DatabaseCreated {
            path: PathBuf::from("/tmp/a.duckdb"),
            title: "A".into(),
            description: "D".into(),
        };
        assert!(create.finish(new, Ok(created.clone())));
        assert_eq!(create.created(), Some(&created));
        assert!(!create.is_running());
    }

    #[test]
    fn import_state_drops_stale_generations_and_collects_damage() {
        let mut import = DatabaseImportState::default();
        let (old, _) = import.begin(DatabaseImportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            sources: vec![PathBuf::from("/tmp/a.pgn")],
        });
        let (new, _) = import.begin(DatabaseImportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            sources: vec![PathBuf::from("/tmp/a.pgn")],
        });
        assert!(!import.apply_progress(old, DatabaseImportProgress::default()));
        let progress = DatabaseImportProgress {
            bytes_read: 12,
            games: 3,
            damaged_games: 1,
            phase: DatabaseImportPhase::Reading,
        };
        assert!(import.apply_progress(new, progress));
        let damage = DatabaseDamage {
            source: PathBuf::from("/tmp/a.pgn"),
            game: 2,
            byte_offset: 10,
            kind: DatabaseDamageKind::IllegalMove,
        };
        assert!(import.apply_damage(new, damage.clone()));
        assert_eq!(import.damaged(), [damage]);
        let summary = DatabaseImportSummary {
            bytes_read: 12,
            games: 3,
            skipped_games: 0,
            damaged_games: 1,
        };
        assert!(import.finish(new, Ok(summary)));
        assert_eq!(import.summary(), Some(summary));
        assert!(!import.is_running());
    }

    #[test]
    fn export_state_drops_stale_generations_and_cancels() {
        let mut export = DatabaseExportState::default();
        let request = DatabaseExportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            target: PathBuf::from("/tmp/a.pgn"),
        };
        let (old, _) = export.begin(request.clone());
        let (new, _) = export.begin(request);
        assert!(!export.finish(old, Ok(DatabaseExportSummary { games: 1, bytes: 2 })));
        assert!(export.apply_progress(
            new,
            DatabaseExportProgress {
                games: 2,
                bytes: 100
            }
        ));
        assert!(export.cancelled(new));
        assert!(!export.is_running());
        let (generation_two, _) = export.begin(DatabaseExportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            target: PathBuf::from("/tmp/a.pgn"),
        });
        assert!(export.finish(generation_two, Err(OperationError::Cancelled)));
        assert_eq!(export.error(), Some(&OperationError::Cancelled));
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

    #[test]
    fn accessors_and_errors_cover_idle_and_list_failures() {
        let mut state = ManageDatabasesState::new(PathBuf::from("/tmp"));
        assert_eq!(state.folder(), Path::new("/tmp"));
        assert!(state.entries().is_empty());
        assert!(state.selected_entry().is_none());
        assert!(!state.loading());
        assert!(state.error().is_none());
        assert!(state.is_stale());
        assert_eq!(state.generation(), 0);
        assert!(state.create_mut().request().target.as_os_str().is_empty());
        assert!(state.import_mut().request().is_none());
        assert!(state.export_mut().request().is_none());
        assert!(!state.select(Path::new("/tmp/missing.duckdb")));
        state.clear_selection();
        state.mark_stale();

        let generation = state.begin_list();
        assert!(state.loading());
        assert!(!state.finish_list(generation.wrapping_add(1), Ok(vec![])));
        assert!(state.finish_list(
            generation,
            Err(crate::browse_databases::ManageDatabasesError::Cancelled)
        ));
        assert_eq!(
            state.error(),
            Some(&crate::browse_databases::ManageDatabasesError::Cancelled)
        );
        assert!(state.is_stale());
        state.dismiss_error();
        assert!(state.error().is_none());

        let generation = state.begin_list();
        assert!(state.finish_list(generation, Ok(vec![entry("/tmp/a.duckdb", "")])));
        assert!(state.select(Path::new("/tmp/a.duckdb")));
        assert_eq!(
            state.selected_entry().map(|entry| entry.path.as_path()),
            Some(Path::new("/tmp/a.duckdb"))
        );
        let next = state.begin_list();
        assert!(state.finish_list(next, Ok(vec![])));
        assert!(state.selected().is_none());
    }

    #[test]
    fn operation_finish_error_and_boundary_branches_are_handled() {
        let mut state = ManageDatabasesState::new(PathBuf::from("/tmp"));
        let generation = state.begin_list();
        state.finish_list(generation, Ok(vec![entry("/tmp/a.duckdb", "")]));
        state.select(Path::new("/tmp/a.duckdb"));
        assert!(state.ask_remove(Path::new("/tmp/a.duckdb")));
        state.finish_operation(Ok(()));
        assert!(state.selected().is_none());
        assert!(state.remove_question().is_none());
        state.finish_operation(Err(crate::browse_databases::ManageDatabasesError::File(
            "rename failed".into(),
        )));
        assert!(state.error().is_some());
        state.dismiss_error();

        state.edit_rename("ignored".into());
        assert!(state.confirm_rename().is_none());
        assert!(state.select(Path::new("/tmp/a.duckdb")));
        state.finish_rename(
            Path::new("/tmp/a.duckdb"),
            Path::new("/tmp/b.duckdb"),
            Ok(()),
        );
        assert_eq!(state.selected(), Some(Path::new("/tmp/b.duckdb")));
        state.finish_rename(
            Path::new("/tmp/missing.duckdb"),
            Path::new("/tmp/other.duckdb"),
            Ok(()),
        );
        state.finish_rename(
            Path::new("/tmp/a.duckdb"),
            Path::new("/tmp/b.duckdb"),
            Err(crate::browse_databases::ManageDatabasesError::InvalidName),
        );
        assert!(state.error().is_some());

        let mut empty = entry("/tmp/x.duckdb", "");
        empty.path = PathBuf::new();
        let generation = state.begin_list();
        state.finish_list(generation, Ok(vec![empty]));
        assert!(state.ask_remove(Path::new("")));
        assert_eq!(
            state
                .remove_question()
                .map(|question| question.title.as_str()),
            Some("")
        );
        state.finish_operation(Ok(()));
    }

    #[test]
    fn operation_state_accessors_and_failure_branches_are_readable() {
        let mut create = DatabaseCreateState::default();
        assert!(create.request().target.as_os_str().is_empty());
        assert!(create.created().is_none());
        assert!(create.error().is_none());
        assert!(!create.is_running());
        let (generation, _) = create.begin();
        assert!(create.is_running());
        assert!(create.finish(generation, Err(OperationError::InvalidTarget)));
        assert_eq!(create.error(), Some(&OperationError::InvalidTarget));
    }

    #[test]
    fn import_state_accessors_and_failure_branches_are_readable() {
        let mut import = DatabaseImportState::default();
        assert_eq!(import.progress(), DatabaseImportProgress::default());
        assert!(import.damaged().is_empty());
        assert!(import.summary().is_none());
        assert!(import.error().is_none());
        assert!(!import.is_running());
        assert_eq!(import.generation(), 0);
        assert!(!import.cancelled(7));
        assert!(!import.apply_progress(7, DatabaseImportProgress::default()));
        let (generation, _) = import.begin(DatabaseImportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            sources: Vec::new(),
        });
        assert_eq!(
            import.request().map(|request| request.database.as_path()),
            Some(Path::new("/tmp/a.duckdb"))
        );
        assert_eq!(import.generation(), generation);
        assert!(!import.apply_damage(
            7,
            DatabaseDamage {
                source: PathBuf::from("/tmp/a.pgn"),
                game: 1,
                byte_offset: 0,
                kind: DatabaseDamageKind::InvalidFen,
            }
        ));
        for game in 0..1_001 {
            assert!(import.apply_damage(
                generation,
                DatabaseDamage {
                    source: PathBuf::from("/tmp/a.pgn"),
                    game,
                    byte_offset: game,
                    kind: DatabaseDamageKind::TooLarge,
                }
            ));
        }
        assert_eq!(import.damaged().len(), 1_000);
        assert!(!import.finish(7, Ok(DatabaseImportSummary::default())));
        let progress = DatabaseImportProgress {
            games: 3,
            ..DatabaseImportProgress::default()
        };
        assert!(import.apply_progress(generation, progress));
        assert_eq!(import.progress(), progress);
        assert!(import.cancelled(generation));
        assert!(!import.is_running());
        assert!(import.finish(generation, Err(OperationError::Cancelled)));
        assert_eq!(import.error(), Some(&OperationError::Cancelled));
    }

    #[test]
    fn export_state_accessors_and_failure_branches_are_readable() {
        let mut export = DatabaseExportState::default();
        assert!(export.request().is_none());
        assert_eq!(export.progress(), DatabaseExportProgress::default());
        assert!(export.summary().is_none());
        assert!(export.error().is_none());
        assert!(!export.is_running());
        assert_eq!(export.generation(), 0);
        assert!(!export.cancelled(5));
        assert!(!export.apply_progress(5, DatabaseExportProgress::default()));
        let request = DatabaseExportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            target: PathBuf::from("/tmp/a.pgn"),
        };
        let (generation, _) = export.begin(request);
        assert_eq!(export.generation(), generation);
        assert!(export.request().is_some());
        let progress = DatabaseExportProgress {
            games: 2,
            bytes: 50,
        };
        assert!(export.apply_progress(generation, progress));
        assert_eq!(export.progress(), progress);
        assert!(!export.finish(5, Ok(DatabaseExportSummary::default())));
        assert!(export.finish(generation, Err(OperationError::InvalidSource)));
        assert_eq!(export.error(), Some(&OperationError::InvalidSource));
        let (generation, _) = export.begin(DatabaseExportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            target: PathBuf::from("/tmp/a.pgn"),
        });
        let summary = DatabaseExportSummary {
            games: 2,
            bytes: 50,
        };
        assert!(export.finish(generation, Ok(summary)));
        assert_eq!(export.summary(), Some(summary));
    }
}
