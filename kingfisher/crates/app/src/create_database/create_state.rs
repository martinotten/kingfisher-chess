//! Window-independent state of the create-database form.

use super::describe_request::{CreateDatabaseRequest, CreatedDatabase};
use super::error::CreateDatabaseError;

/// Form values, running state and failure of creating a database.
#[derive(Clone, Debug)]
pub struct CreateDatabaseState {
    request: CreateDatabaseRequest,
    error: Option<CreateDatabaseError>,
    running: bool,
    generation: u64,
}

impl Default for CreateDatabaseState {
    fn default() -> Self {
        Self::new()
    }
}

impl CreateDatabaseState {
    /// Creates an empty form state.
    pub fn new() -> Self {
        Self {
            request: CreateDatabaseRequest {
                target: std::path::PathBuf::new(),
                title: String::new(),
                description: String::new(),
            },
            error: None,
            running: false,
            generation: 0,
        }
    }

    /// Current form request.
    pub fn request(&self) -> &CreateDatabaseRequest {
        &self.request
    }

    /// Edits the form values.
    pub fn edit(&mut self, request: CreateDatabaseRequest) {
        self.request = request;
        self.error = None;
    }

    /// Last error.
    pub fn error(&self) -> Option<&CreateDatabaseError> {
        self.error.as_ref()
    }

    /// Whether creation is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Begins creation for the current form values.
    pub fn begin(&mut self) -> (u64, CreateDatabaseRequest) {
        self.generation = self.generation.wrapping_add(1);
        self.error = None;
        self.running = true;
        (self.generation, self.request.clone())
    }

    /// Applies a creation result. The form is empty again once the database is there.
    pub fn finish(
        &mut self,
        generation: u64,
        result: Result<CreatedDatabase, CreateDatabaseError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        match result {
            Ok(_) => self.edit(Self::new().request),
            Err(error) => self.error = Some(error),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn request() -> CreateDatabaseRequest {
        CreateDatabaseRequest {
            target: PathBuf::from("/tmp/a.duckdb"),
            title: "A".into(),
            description: "D".into(),
        }
    }

    #[test]
    fn create_databases_form_owns_values_result_and_stale_finish() {
        let mut state = CreateDatabaseState::new();
        state.edit(request());
        let (old, sent) = state.begin();
        assert_eq!(sent, request());
        assert!(state.is_running());
        state.edit(CreateDatabaseRequest {
            title: "B".into(),
            ..request()
        });
        let (new, _) = state.begin();
        assert_ne!(old, new);
        assert!(!state.finish(
            old,
            Ok(CreatedDatabase {
                path: PathBuf::from("/tmp/old.duckdb"),
                title: "A".into(),
                description: "D".into(),
            })
        ));
        let created = CreatedDatabase {
            path: PathBuf::from("/tmp/a.duckdb"),
            title: "B".into(),
            description: "D".into(),
        };
        assert_eq!(state.request().title, "B");
        assert!(state.finish(new, Ok(created)));
        assert_eq!(state.request(), CreateDatabaseState::new().request());
        assert!(!state.is_running());
    }

    #[test]
    fn failed_create_reports_typed_error() {
        let mut state = CreateDatabaseState::new();
        state.edit(request());
        let (generation, _) = state.begin();
        assert!(state.finish(generation, Err(CreateDatabaseError::InvalidTarget)));
        assert_eq!(state.error(), Some(&CreateDatabaseError::InvalidTarget));
        state.edit(request());
        assert!(state.error().is_none());
    }

    #[test]
    fn default_form_is_empty_and_request_can_be_read() {
        let mut state = CreateDatabaseState::default();
        assert_eq!(state.request().title, "");
        assert!(state.error().is_none());
        assert!(!state.is_running());
        state.edit(request());
        assert_eq!(state.request(), &request());
    }
}
