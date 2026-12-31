//! Listing database files and filling their metadata as results arrive.

use super::super::describe_databases::{DatabaseEntry, DatabaseFile, DatabaseInfo};
use super::super::error::ManageDatabasesError;
use super::{DatabaseInspection, ManageDatabasesState};

impl ManageDatabasesState {
    /// Applies a list result for `generation`.
    pub fn finish_list(
        &mut self,
        generation: u64,
        result: Result<Vec<DatabaseFile>, ManageDatabasesError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        match result {
            Ok(files) => {
                self.entries = files.into_iter().map(DatabaseEntry::new).collect();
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

    /// Returns the next listed file that still needs its metadata read.
    pub fn next_inspection(&mut self) -> Option<DatabaseInspection> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.info.is_none() && entry.problem.is_none() && !entry.inspecting)?;
        entry.inspecting = true;
        Some(DatabaseInspection {
            generation: self.generation,
            path: entry.path.clone(),
        })
    }

    /// Applies one metadata result. Late results for an older list are ignored.
    pub fn finish_inspection(
        &mut self,
        inspection: &DatabaseInspection,
        result: Result<DatabaseInfo, ManageDatabasesError>,
    ) -> bool {
        if inspection.generation != self.generation {
            return false;
        }
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.path == inspection.path)
        else {
            return false;
        };
        entry.inspecting = false;
        match result {
            Ok(info) => {
                entry.info = Some(info);
                entry.problem = None;
            }
            Err(error) => {
                entry.info = None;
                entry.problem = Some(error);
            }
        }
        true
    }
}
