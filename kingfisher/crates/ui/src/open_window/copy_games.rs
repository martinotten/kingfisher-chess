//! Copying everything a search found into another database.
//!
//! The games travel through a file: writing and reading PGN loses nothing, and
//! the import already skips games the other database has.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesFlow, ExportRequest, ExportSelection,
};
use kingfisher_app::find_games::{FindGamesFlow, FindGamesRequest};
use kingfisher_app::import_games::{ImportGamesError, ImportRequest};
use kingfisher_app::run_jobs::Cancel;

use super::Workspace;
use super::export_games::ExportSource;
use super::find_games::FoundJob;
use super::insert_game::InsertSubject;

/// The games to copy and what brings them into the file.
pub(super) struct CopySource {
    source: ExportSource,
    finder: Arc<FindGamesFlow>,
    export: Arc<ExportGamesFlow>,
}

impl CopySource {
    /// Writes the games into `file`.
    pub(super) fn write(&self, file: &Path, cancel: &Cancel) -> Result<(), ImportGamesError> {
        let request = ExportRequest {
            database: self.source.database.clone(),
            target: file.to_path_buf(),
            selection: ExportSelection::All,
        };
        self.source
            .name_games(&self.finder, request, cancel)
            .and_then(|request| self.export.run(&request, cancel, &mut |_| {}))
            .map(|_| ())
            .map_err(import_error)
    }

    pub(super) fn clean_up(&self, file: &Path) {
        self.export.discard(file);
    }
}

fn import_error(error: ExportGamesError) -> ImportGamesError {
    match error {
        ExportGamesError::Cancelled => ImportGamesError::Cancelled,
        ExportGamesError::DiskFull(path) => ImportGamesError::DiskFull(path),
        ExportGamesError::ReadOnlyFolder(path) => ImportGamesError::ReadOnlyFolder(path),
        error => ImportGamesError::DatabaseFailed(error.to_string()),
    }
}

impl Workspace {
    /// Asks for the database that takes the games of the shown search.
    pub(super) fn ask_copy_found(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = self.find_state().map(|state| state.request().clone()) {
            self.ask_database_for(InsertSubject::Found(Box::new(search)), cx);
        }
    }

    pub(super) fn copy_found_games(
        &mut self,
        search: FindGamesRequest,
        database: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let copied = CopySource {
            source: ExportSource {
                database: search.database.clone(),
                search: Some(search),
            },
            finder: Arc::clone(&self.databases.find.flow),
            export: Arc::clone(&self.databases.export.flow),
        };
        let request = ImportRequest {
            sources: vec![database.with_extension("copying.pgn")],
            database,
        };
        self.databases.last_filled = Some(request.database.clone());
        self.databases.find.job = Some(FoundJob::Copy);
        self.start_import(request, Some(copied), cx);
    }
}
