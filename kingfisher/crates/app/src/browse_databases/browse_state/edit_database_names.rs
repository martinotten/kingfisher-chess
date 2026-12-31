//! Renaming and removing listed databases with numbered operation jobs.

use std::path::Path;

use super::super::describe_databases::{DatabaseEntry, DatabaseLabels, DatabaseRename};
use super::super::error::ManageDatabasesError;
use super::{
    DatabaseRemoveJob, DatabaseRenameJob, ManageDatabasesState, RemoveQuestion, RenameQuestion,
    path_from_name, title_of,
};

impl ManageDatabasesState {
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

    /// Confirms removal and returns the numbered job to run.
    pub fn confirm_remove(&mut self) -> Option<DatabaseRemoveJob> {
        let question = self.remove_question.take()?;
        let id = self.next_operation_id();
        Some(DatabaseRemoveJob {
            id,
            path: question.path,
        })
    }

    /// Applies a removal result, ignoring late or foreign jobs.
    pub fn finish_remove(
        &mut self,
        job: &DatabaseRemoveJob,
        result: Result<(), ManageDatabasesError>,
    ) -> bool {
        if !self.accept_operation(job.id) {
            return false;
        }
        match result {
            Ok(()) => {
                self.error = None;
                self.entries.retain(|entry| entry.path != job.path);
                if self.selected.as_deref() == Some(job.path.as_path()) {
                    self.selected = None;
                }
            }
            Err(error) => self.error = Some(error),
        }
        true
    }

    /// Opens the rename form with the present names.
    pub fn ask_rename(&mut self, path: &Path) -> bool {
        let Some(entry) = self.entries.iter().find(|entry| entry.path == path) else {
            return false;
        };
        let name = entry
            .path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let info = entry.info.as_ref();
        self.rename_question = Some(RenameQuestion {
            from: entry.path.clone(),
            labels: DatabaseLabels {
                name,
                title: info.map(|info| info.title.clone()).unwrap_or_default(),
                description: info
                    .map(|info| info.description.clone())
                    .unwrap_or_default(),
            },
        });
        self.rename_problem = None;
        true
    }

    /// Edits the proposed names.
    pub fn edit_rename(&mut self, labels: DatabaseLabels) {
        if let Some(question) = self.rename_question.as_mut() {
            question.labels = labels;
        }
        self.rename_problem = None;
    }

    /// Cancels the rename form.
    pub fn cancel_rename(&mut self) {
        self.rename_question = None;
        self.rename_problem = None;
    }

    /// Confirms the rename form and returns the numbered job to run.
    pub fn confirm_rename(&mut self) -> Option<DatabaseRenameJob> {
        let question = self.rename_question.as_ref()?;
        let to = match path_from_name(question, &question.labels.name) {
            Ok(path) => path,
            Err(error) => {
                self.rename_problem = Some(error);
                return None;
            }
        };
        let question = self.rename_question.take()?;
        self.rename_problem = None;
        let id = self.next_operation_id();
        Some(DatabaseRenameJob {
            id,
            rename: DatabaseRename {
                from: question.from,
                to,
                title: question.labels.title.trim().to_owned(),
                description: question.labels.description.trim().to_owned(),
            },
        })
    }

    /// Applies a rename result, ignoring late or foreign jobs.
    pub fn finish_rename(
        &mut self,
        job: &DatabaseRenameJob,
        result: Result<(), ManageDatabasesError>,
    ) -> bool {
        if !self.accept_operation(job.id) {
            return false;
        }
        match result {
            Ok(()) => {
                self.error = None;
                let mut entries = self.entries.iter_mut();
                if let Some(entry) = entries.find(|entry| entry.path == job.rename.from) {
                    apply_names(entry, &job.rename);
                }
                if self.selected.as_deref() == Some(job.rename.from.as_path()) {
                    self.selected = Some(job.rename.to.clone());
                }
            }
            Err(error) => self.error = Some(error),
        }
        true
    }

    fn next_operation_id(&mut self) -> u64 {
        self.operation_id = self.operation_id.wrapping_add(1);
        self.active_operation = Some(self.operation_id);
        self.operation_id
    }

    fn accept_operation(&mut self, id: u64) -> bool {
        if self.active_operation != Some(id) {
            return false;
        }
        self.active_operation = None;
        true
    }
}

fn apply_names(entry: &mut DatabaseEntry, rename: &DatabaseRename) {
    entry.path.clone_from(&rename.to);
    if let Some(info) = entry.info.as_mut() {
        info.title.clone_from(&rename.title);
        info.description.clone_from(&rename.description);
    }
}

#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "validation and operation tests walk name rules and job results in one place"
)]
#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::browse_databases::{DatabaseFile, DatabaseName};

    #[test]
    fn database_names_strip_extension_and_reject_bad_names() {
        let name = DatabaseName::new("  openings.duckdb ").expect("valid");
        assert_eq!(name.as_str(), "openings");
        assert_eq!(
            DatabaseName::new("openings.DUCKDB")
                .expect("valid")
                .as_str(),
            "openings"
        );
        assert_eq!(name.file_name(), "openings.duckdb");
        assert_eq!(
            name.path_in(Path::new("/tmp")),
            Path::new("/tmp/openings.duckdb")
        );
        for bad in [
            "",
            "  ",
            "CON",
            "CON.txt",
            "lpt1.x",
            "a/b",
            "a?b",
            "a.",
            "x".repeat(249).as_str(),
        ] {
            assert_eq!(
                DatabaseName::new(bad),
                Err(ManageDatabasesError::InvalidName)
            );
        }
    }

    #[test]
    fn removing_and_renaming_other_entries_keeps_the_selected_path() {
        let mut state = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
        let generation = state.begin_list();
        state.finish_list(
            generation,
            Ok(vec![
                DatabaseFile {
                    path: PathBuf::from("/tmp/db/a.duckdb"),
                    bytes: 2048,
                },
                DatabaseFile {
                    path: PathBuf::from("/tmp/db/b.duckdb"),
                    bytes: 2048,
                },
            ]),
        );
        assert!(state.select(Path::new("/tmp/db/b.duckdb")));
        assert!(state.ask_remove(Path::new("/tmp/db/a.duckdb")));
        let remove = state.confirm_remove().expect("remove");
        assert!(state.finish_remove(&remove, Ok(())));
        assert_eq!(state.selected(), Some(Path::new("/tmp/db/b.duckdb")));
        state.edit_rename(DatabaseLabels {
            name: "ignored".into(),
            ..DatabaseLabels::default()
        });
        assert!(state.ask_rename(Path::new("/tmp/db/b.duckdb")));
        state.edit_rename(DatabaseLabels {
            name: "renamed".into(),
            ..DatabaseLabels::default()
        });
        let rename = state.confirm_rename().expect("rename");
        assert!(state.finish_rename(&rename, Ok(())));
        assert_eq!(state.selected(), Some(Path::new("/tmp/db/renamed.duckdb")));
        assert!(state.ask_rename(Path::new("/tmp/db/renamed.duckdb")));
        let second = state.confirm_rename().expect("second rename");
        assert!(state.finish_rename(&second, Ok(())));
        assert_eq!(state.selected(), Some(Path::new("/tmp/db/renamed.duckdb")));
    }
}
