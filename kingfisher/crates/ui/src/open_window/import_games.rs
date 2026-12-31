//! Connecting PGN imports from the databases page to the import flow.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::import_games::{
    ImportEvent, ImportGamesError, ImportGamesFlow, ImportRequest, ImportUpdate,
};
use kingfisher_app::run_jobs::Cancel;

use super::copy_games::CopySource;
use super::report_problems::prompt_problem;
use super::show_databases::forward_updates;
use super::{JobFailure, Workspace};
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

pub(super) struct ImportGamesPage {
    pub(super) flow: Arc<ImportGamesFlow>,
    pub(super) cancel: Option<Cancel>,
}

impl ImportGamesPage {
    pub(super) fn new(port: Arc<dyn kingfisher_app::import_games::ImportGamesPort>) -> Self {
        Self {
            flow: Arc::new(ImportGamesFlow::new(port)),
            cancel: None,
        }
    }
}

impl Workspace {
    pub(super) fn prompt_database_import(&mut self, database: PathBuf, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.prompt_existing_paths(cx, tr!(language, "manage.import"), move |ws, result, cx| {
            let language = Language::current(cx);
            match result {
                Ok(Some(paths)) if !paths.is_empty() => {
                    ws.start_database_import(database, paths, cx);
                }
                Ok(_) => {}
                Err(error) => ws.emit_problem(prompt_problem(language, &error), cx),
            }
        });
    }

    pub(super) fn start_database_import(
        &mut self,
        database: PathBuf,
        sources: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.start_import(ImportRequest { database, sources }, None, cx);
    }

    /// Imports the files of `request`. Games to copy are written into the first one before.
    pub(super) fn start_import(
        &mut self,
        request: ImportRequest,
        copied: Option<CopySource>,
        cx: &mut Context<Self>,
    ) {
        if self.databases.browse.state.import.is_running() {
            let language = Language::current(cx);
            self.emit_problem(
                Problem::new(
                    tr!(language, "manage.import.running"),
                    tr!(language, "manage.import.wait"),
                ),
                cx,
            );
            return;
        }
        let now = cx.background_executor().now();
        let (generation, request) = self.databases.browse.state.import.begin(request, now);
        let cancel = Cancel::new();
        self.databases.import.cancel = Some(cancel.clone());
        self.publish_databases(cx);
        let flow = Arc::clone(&self.databases.import.flow);
        let (sender, receiver) = futures_channel::mpsc::unbounded();
        forward_updates(cx, receiver, move |workspace, update, cx| {
            workspace.apply_database_import_update(generation, update, cx);
        });
        self.spawn_job(
            cx,
            move || {
                let mut report = |event| drop(sender.unbounded_send(import_update(event)));
                let result = match (&copied, request.sources.first()) {
                    (Some(copied), Some(file)) => {
                        let written = copied.write(file, &cancel);
                        let result =
                            written.and_then(|()| flow.run(&request, &cancel, &mut report));
                        copied.clean_up(file);
                        result
                    }
                    _ => flow.run(&request, &cancel, &mut report),
                };
                drop(sender.unbounded_send(ImportUpdate::Finished(result)));
            },
            move |workspace, result, cx| {
                if let Err(failure) = result {
                    workspace.database_import_job_failed(generation, failure, cx);
                }
            },
        );
    }

    pub(super) fn cancel_database_import(&mut self) {
        if let Some(cancel) = self.databases.import.cancel.take() {
            cancel.cancel();
        }
    }

    fn apply_database_import_update(
        &mut self,
        generation: u64,
        update: ImportUpdate,
        cx: &mut Context<Self>,
    ) {
        let finished = matches!(&update, ImportUpdate::Finished(_));
        if self
            .databases
            .browse
            .state
            .import
            .apply_update(generation, update)
        {
            if finished {
                self.databases.import.cancel = None;
            }
            self.publish_databases(cx);
            if finished {
                self.imported_database_changed(cx);
                self.refresh_catalogue(cx);
                self.database_job_ended(cx);
            }
        }
    }

    fn imported_database_changed(&mut self, cx: &mut Context<Self>) {
        let request = self.databases.browse.state.import.request();
        if let Some(database) = request.map(|request| request.database.clone()) {
            self.database_changed(&database, cx);
        }
    }

    fn database_import_job_failed(
        &mut self,
        generation: u64,
        failure: JobFailure,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        self.emit_problem(
            super::report_problems::job_failure_problem(language, failure),
            cx,
        );
        if self.databases.browse.state.import.apply_update(
            generation,
            ImportUpdate::Finished(Err(ImportGamesError::DatabaseFailed(
                "import job did not finish".into(),
            ))),
        ) {
            self.databases.import.cancel = None;
            self.publish_databases(cx);
            self.database_job_ended(cx);
        }
    }
}

fn import_update(event: ImportEvent) -> ImportUpdate {
    match event {
        ImportEvent::Progress(progress) => ImportUpdate::Progress(progress),
        ImportEvent::Damaged(damage) => ImportUpdate::Damaged(damage),
    }
}
