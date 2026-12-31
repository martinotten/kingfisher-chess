//! Connecting the create-database form to its flow and worker job.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabaseFlow, CreateDatabaseRequest, CreatedDatabase,
};
use kingfisher_app::run_jobs::Cancel;

use super::{JobFailure, Workspace};

pub(super) struct CreateDatabasePage {
    pub(super) flow: Arc<CreateDatabaseFlow>,
    pub(super) cancel: Option<Cancel>,
}

impl CreateDatabasePage {
    pub(super) fn new(port: Arc<dyn kingfisher_app::create_database::CreateDatabasePort>) -> Self {
        Self {
            flow: Arc::new(CreateDatabaseFlow::new(port)),
            cancel: None,
        }
    }
}

impl Workspace {
    pub(super) fn edit_create_request(
        &mut self,
        request: CreateDatabaseRequest,
        cx: &mut Context<Self>,
    ) {
        self.databases.browse.state.create.edit(request);
        self.publish_databases(cx);
    }

    pub(super) fn start_database_create(
        &mut self,
        request: CreateDatabaseRequest,
        cx: &mut Context<Self>,
    ) {
        if self.databases.browse.state.create.is_running() {
            return;
        }
        self.databases.browse.state.create.edit(request);
        let (generation, sent) = self.databases.browse.state.create.begin();
        let cancel = Cancel::new();
        self.databases.create.cancel = Some(cancel.clone());
        self.publish_databases(cx);
        let flow = Arc::clone(&self.databases.create.flow);
        self.spawn_job(
            cx,
            move || flow.run(&sent, &cancel),
            move |workspace, result, cx| {
                workspace.finish_database_create(generation, result, cx);
            },
        );
    }

    pub(super) fn cancel_database_create(&mut self) {
        if let Some(cancel) = self.databases.create.cancel.take() {
            cancel.cancel();
        }
    }

    fn finish_database_create(
        &mut self,
        generation: u64,
        result: Result<Result<CreatedDatabase, CreateDatabaseError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let result = self.finished_job(result, CreateDatabaseError::Cancelled, cx);
        let created = result.as_ref().ok().map(|created| created.path.clone());
        if self
            .databases
            .browse
            .state
            .create
            .finish(generation, result)
        {
            self.databases.create.cancel = None;
            self.publish_databases(cx);
            if let Some(path) = created {
                self.show_created_database(path, cx);
            }
            self.database_job_ended(cx);
        }
    }

    fn show_created_database(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let view = self.databases.browse.view.clone();
        view.update(cx, |view, cx| view.close_create(cx));
        self.databases.browse.state.catalog.select_new(path);
        self.refresh_catalogue(cx);
        self.focus_active(cx);
    }
}
