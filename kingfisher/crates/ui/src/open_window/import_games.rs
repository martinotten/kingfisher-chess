//! Connecting PGN imports from the databases page to the import flow.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::import_games::{
    ImportEvent, ImportGamesError, ImportGamesFlow, ImportRequest, ImportUpdate,
};
use kingfisher_app::run_jobs::Cancel;

use super::report_problems::prompt_problem;
use super::show_databases::forward_updates;
use super::{JobFailure, Workspace};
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
                    ws.start_database_import(database.clone(), paths, cx);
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
        if let Some(cancel) = self.databases.import.cancel.take() {
            cancel.cancel();
        }
        let now = cx.background_executor().now();
        let request = ImportRequest { database, sources };
        let (generation, request) = self
            .databases
            .browse
            .state
            .import
            .begin(request, now, None);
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
                let result = flow.run(&request, &cancel, &mut |event| {
                    let update = import_update(event);
                    let _ = sender.unbounded_send(update);
                });
                let _ = sender.unbounded_send(ImportUpdate::Finished(result));
            },
            move |workspace, result, cx| {
                if let Err(failure) = result {
                    workspace.database_import_job_failed(generation, failure, cx);
                }
            },
        );
    }

    pub(super) fn cancel_database_import(&mut self, _cx: &mut Context<Self>) {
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
        let finished = matches!(&update, ImportUpdate::Finished(Ok(_)));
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
                self.refresh_catalogue(cx);
            }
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
        }
    }
}

fn import_update(event: ImportEvent) -> ImportUpdate {
    match event {
        ImportEvent::Progress(progress) => ImportUpdate::Progress(progress),
        ImportEvent::Damaged(damage) => ImportUpdate::Damaged(damage),
    }
}
