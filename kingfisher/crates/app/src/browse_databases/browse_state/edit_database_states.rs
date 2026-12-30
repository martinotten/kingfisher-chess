//! State of the create, import and export forms on the database page.

use super::super::describe_databases::{
    DatabaseCreateForm, DatabaseCreated, DatabaseDamage, DatabaseExportProgress,
    DatabaseExportRequest, DatabaseExportSummary, DatabaseImportProgress, DatabaseImportRequest,
    DatabaseImportSummary, OperationError,
};

/// State of the create form.
#[derive(Clone, Debug, Default)]
pub struct DatabaseCreateState {
    request: DatabaseCreateForm,
    created: Option<DatabaseCreated>,
    error: Option<OperationError>,
    running: bool,
    generation: u64,
}

impl DatabaseCreateState {
    /// Form values.
    pub fn request(&self) -> &DatabaseCreateForm {
        &self.request
    }

    /// Edits the form values.
    pub fn edit(&mut self, request: DatabaseCreateForm) {
        self.request = request;
        self.error = None;
    }

    /// Last created database.
    pub fn created(&self) -> Option<&DatabaseCreated> {
        self.created.as_ref()
    }

    /// Last error.
    pub fn error(&self) -> Option<&OperationError> {
        self.error.as_ref()
    }

    /// Whether creation is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Begins creation for the current values.
    pub fn begin(&mut self) -> (u64, DatabaseCreateForm) {
        self.generation = self.generation.wrapping_add(1);
        self.created = None;
        self.error = None;
        self.running = true;
        (self.generation, self.request.clone())
    }

    /// Applies a creation result.
    pub fn finish(
        &mut self,
        generation: u64,
        result: Result<DatabaseCreated, OperationError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        match result {
            Ok(created) => {
                self.created = Some(created);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }
}

/// State of an import operation.
#[derive(Clone, Debug, Default)]
pub struct DatabaseImportState {
    request: Option<DatabaseImportRequest>,
    progress: DatabaseImportProgress,
    damaged: Vec<DatabaseDamage>,
    summary: Option<DatabaseImportSummary>,
    error: Option<OperationError>,
    running: bool,
    generation: u64,
}

impl DatabaseImportState {
    /// Import request.
    pub fn request(&self) -> Option<&DatabaseImportRequest> {
        self.request.as_ref()
    }

    /// Progress counters.
    pub fn progress(&self) -> DatabaseImportProgress {
        self.progress
    }

    /// Damaged games.
    pub fn damaged(&self) -> &[DatabaseDamage] {
        &self.damaged
    }

    /// Result of the finished import.
    pub fn summary(&self) -> Option<DatabaseImportSummary> {
        self.summary
    }

    /// Last error.
    pub fn error(&self) -> Option<&OperationError> {
        self.error.as_ref()
    }

    /// Whether the import is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Current generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Starts a fresh import state.
    pub fn begin(&mut self, request: DatabaseImportRequest) -> (u64, DatabaseImportRequest) {
        self.generation = self.generation.wrapping_add(1);
        self.request = Some(request.clone());
        self.progress = DatabaseImportProgress::default();
        self.damaged.clear();
        self.summary = None;
        self.error = None;
        self.running = true;
        (self.generation, request)
    }

    /// Applies progress counters.
    pub fn apply_progress(&mut self, generation: u64, progress: DatabaseImportProgress) -> bool {
        if generation != self.generation {
            return false;
        }
        self.progress = progress;
        true
    }

    /// Adds one damaged game report.
    pub fn apply_damage(&mut self, generation: u64, damage: DatabaseDamage) -> bool {
        if generation != self.generation {
            return false;
        }
        if self.damaged.len() < 1_000 {
            self.damaged.push(damage);
        }
        true
    }

    /// Finishes the import with a summary or error.
    pub fn finish(
        &mut self,
        generation: u64,
        result: Result<DatabaseImportSummary, OperationError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        match result {
            Ok(summary) => {
                self.summary = Some(summary);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }

    /// Marks cancellation without an error.
    pub fn cancelled(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        true
    }
}

/// State of an export operation.
#[derive(Clone, Debug, Default)]
pub struct DatabaseExportState {
    request: Option<DatabaseExportRequest>,
    progress: DatabaseExportProgress,
    summary: Option<DatabaseExportSummary>,
    error: Option<OperationError>,
    running: bool,
    generation: u64,
}

impl DatabaseExportState {
    /// Export request.
    pub fn request(&self) -> Option<&DatabaseExportRequest> {
        self.request.as_ref()
    }

    /// Progress counters.
    pub fn progress(&self) -> DatabaseExportProgress {
        self.progress
    }

    /// Result of the finished export.
    pub fn summary(&self) -> Option<DatabaseExportSummary> {
        self.summary
    }

    /// Last error.
    pub fn error(&self) -> Option<&OperationError> {
        self.error.as_ref()
    }

    /// Whether the export is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Current generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Starts a fresh export state.
    pub fn begin(&mut self, request: DatabaseExportRequest) -> (u64, DatabaseExportRequest) {
        self.generation = self.generation.wrapping_add(1);
        self.request = Some(request.clone());
        self.progress = DatabaseExportProgress::default();
        self.summary = None;
        self.error = None;
        self.running = true;
        (self.generation, request)
    }

    /// Applies progress counters.
    pub fn apply_progress(&mut self, generation: u64, progress: DatabaseExportProgress) -> bool {
        if generation != self.generation {
            return false;
        }
        self.progress = progress;
        true
    }

    /// Finishes the export with a summary or error.
    pub fn finish(
        &mut self,
        generation: u64,
        result: Result<DatabaseExportSummary, OperationError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        match result {
            Ok(summary) => {
                self.summary = Some(summary);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }

    /// Marks cancellation without an error.
    pub fn cancelled(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        true
    }
}
