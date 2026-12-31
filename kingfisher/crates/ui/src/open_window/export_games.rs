//! Connecting database exports to the export flow and atomic PGN writer.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesFlow, ExportRequest, ExportSelection, ExportUpdate,
};
use kingfisher_app::run_jobs::Cancel;

use super::report_problems::prompt_problem;
use super::show_databases::forward_updates;
use super::{JobFailure, Workspace};
use crate::translate_text::Language;

pub(super) struct ExportGamesPage {
    pub(super) flow: Arc<ExportGamesFlow>,
    pub(super) cancel: Option<Cancel>,
}

impl ExportGamesPage {
    pub(super) fn new(
        port: Arc<dyn kingfisher_app::export_games::ExportGamesPort>,
        target: Arc<dyn kingfisher_app::export_games::ExportTargetPort>,
    ) -> Self {
        Self {
            flow: Arc::new(ExportGamesFlow::new(port, target)),
            cancel: None,
        }
    }
}

impl Workspace {
    pub(super) fn prompt_database_export(&mut self, database: PathBuf, cx: &mut Context<Self>) {
        let suggested = database
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map_or_else(|| "export.pgn".to_owned(), |stem| format!("{stem}.pgn"));
        self.prompt_new_path(cx, Some(&suggested), move |ws, result, cx| {
            let language = Language::current(cx);
            match result {
                Ok(Some(target)) => {
                    ws.start_database_export(database, target, cx);
                }
                Ok(None) => {}
                Err(error) => ws.emit_problem(prompt_problem(language, &error), cx),
            }
        });
    }

    pub(super) fn start_database_export(
        &mut self,
        database: PathBuf,
        target: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if self.databases.browse.state.export.is_running() {
            return;
        }
        let request = ExportRequest {
            database,
            target,
            selection: ExportSelection::All,
        };
        let (generation, request) = self.databases.browse.state.export.begin(request);
        let cancel = Cancel::new();
        self.databases.export.cancel = Some(cancel.clone());
        self.publish_databases(cx);
        let flow = Arc::clone(&self.databases.export.flow);
        let (sender, receiver) = futures_channel::mpsc::unbounded();
        forward_updates(cx, receiver, move |workspace, update, cx| {
            workspace.apply_database_export_update(generation, update, cx);
        });
        self.spawn_job(
            cx,
            move || {
                let result = flow.run(&request, &cancel, &mut |update| {
                    drop(sender.unbounded_send(update));
                });
                drop(sender.unbounded_send(ExportUpdate::Finished(result)));
            },
            move |workspace, result, cx| {
                if let Err(failure) = result {
                    workspace.database_export_job_failed(generation, failure, cx);
                }
            },
        );
    }

    pub(super) fn cancel_database_export(&mut self) {
        if let Some(cancel) = self.databases.export.cancel.take() {
            cancel.cancel();
        }
    }

    fn apply_database_export_update(
        &mut self,
        generation: u64,
        update: ExportUpdate,
        cx: &mut Context<Self>,
    ) {
        let finished = matches!(&update, ExportUpdate::Finished(_));
        if self
            .databases
            .browse
            .state
            .export
            .apply_update(generation, update)
        {
            if finished {
                self.databases.export.cancel = None;
            }
            self.publish_databases(cx);
            if finished {
                self.database_job_ended(cx);
            }
        }
    }

    fn database_export_job_failed(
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
        if self.databases.browse.state.export.apply_update(
            generation,
            ExportUpdate::Finished(Err(ExportGamesError::Failed(
                "export job did not finish".into(),
            ))),
        ) {
            self.databases.export.cancel = None;
            self.publish_databases(cx);
            self.database_job_ended(cx);
        }
    }
}
