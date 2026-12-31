//! Connecting the create-database form to its flow and worker job.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabaseFlow, CreateDatabaseRequest, CreatedDatabase,
};
use kingfisher_app::run_jobs::Cancel;

use super::{JobFailure, Workspace};
use crate::translate_text::Language;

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
        if let Some(cancel) = self.databases.create.cancel.take() {
            cancel.cancel();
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

    pub(super) fn cancel_database_create(&mut self, _cx: &mut Context<Self>) {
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
        let result = match result {
            Ok(result) => result,
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(
                    super::report_problems::job_failure_problem(language, failure),
                    cx,
                );
                Err(CreateDatabaseError::Cancelled)
            }
        };
        let created = matches!(result, Ok(_));
        if self.databases.browse.state.create.finish(generation, result) {
            self.databases.create.cancel = None;
            self.publish_databases(cx);
            if created {
                self.refresh_catalogue(cx);
            }
        }
    }
}
