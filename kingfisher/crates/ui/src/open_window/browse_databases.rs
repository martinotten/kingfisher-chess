//! Connecting the database catalogue view to its flow and jobs.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity, WeakEntity};

use kingfisher_app::browse_databases::{
    DatabaseCatalogPort, DatabaseRemoveJob, DatabaseRenameJob, ManageDatabasesError,
};
use kingfisher_app::run_jobs::Cancel;

use super::report_problems::job_failure_problem;
use super::{JobFailure, Workspace};
use crate::browse_databases::{
    BrowseDatabasesState, ManageDatabasesAccess, ManageDatabasesEvent, ManageDatabasesView,
};
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

pub(super) struct BrowseDatabasesPage {
    pub(super) state: BrowseDatabasesState,
    pub(super) slot: Rc<RefCell<Option<Arc<BrowseDatabasesState>>>>,
    pub(super) view: Entity<ManageDatabasesView>,
    pub(super) port: Arc<dyn DatabaseCatalogPort>,
    pub(super) cancel: Cancel,
}

impl BrowseDatabasesPage {
    pub(super) fn new(
        port: Arc<dyn DatabaseCatalogPort>,
        state: BrowseDatabasesState,
        weak: WeakEntity<Workspace>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let slot = Rc::new(RefCell::new(Some(Arc::new(state.clone()))));
        let read_slot = Rc::clone(&slot);
        let access = ManageDatabasesAccess::new(move |_| read_slot.borrow().clone());
        let view = cx.new(|cx| {
            let mut view = ManageDatabasesView::new(access, cx);
            let event_weak = weak;
            view.set_event_handler(move |event, cx| {
                let weak = event_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |workspace, cx| {
                        workspace.on_manage_databases_event(event, cx);
                    }));
                });
            });
            view
        });
        Self {
            state,
            slot,
            view,
            port,
            cancel: Cancel::new(),
        }
    }
}

impl Workspace {
    pub(super) fn refresh_catalogue(&mut self, cx: &mut Context<Self>) {
        self.databases.browse.cancel.cancel();
        self.databases.browse.cancel = Cancel::new();
        let cancel = self.databases.browse.cancel.clone();
        let port = Arc::clone(&self.databases.browse.port);
        let folder = self.databases.browse.state.catalog.folder().to_path_buf();
        self.databases.browse.state.catalog.mark_stale();
        let generation = self.databases.browse.state.catalog.begin_list();
        self.publish_databases(cx);
        self.spawn_job(
            cx,
            move || port.list(&folder, &cancel),
            move |workspace, result, cx| {
                let result = match result {
                    Ok(result) => result,
                    Err(failure) => {
                        workspace.report_job_failure(failure, cx);
                        Err(ManageDatabasesError::Cancelled)
                    }
                };
                if workspace
                    .databases
                    .browse
                    .state
                    .catalog
                    .finish_list(generation, result)
                {
                    workspace.publish_databases(cx);
                    workspace.run_next_database_inspection(cx);
                }
            },
        );
    }

    fn report_job_failure(&mut self, failure: JobFailure, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
    }

    fn run_next_database_inspection(&mut self, cx: &mut Context<Self>) {
        let Some(inspection) = self.databases.browse.state.catalog.next_inspection() else {
            return;
        };
        let port = Arc::clone(&self.databases.browse.port);
        let cancel = self.databases.browse.cancel.clone();
        let path = inspection.path.clone();
        self.publish_databases(cx);
        self.spawn_job(
            cx,
            move || port.inspect(&path, &cancel),
            move |workspace, result, cx| {
                workspace.finish_database_inspection(inspection, result, cx);
            },
        );
    }

    fn finish_database_inspection(
        &mut self,
        inspection: kingfisher_app::browse_databases::DatabaseInspection,
        result: Result<Result<kingfisher_app::browse_databases::DatabaseInfo, ManageDatabasesError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let result = match result {
            Ok(result) => result,
            Err(failure) => {
                self.report_job_failure(failure, cx);
                Err(ManageDatabasesError::Cancelled)
            }
        };
        if self
            .databases
            .browse
            .state
            .catalog
            .finish_inspection(&inspection, result)
        {
            self.publish_databases(cx);
            self.run_next_database_inspection(cx);
        }
    }

    pub(super) fn on_manage_databases_event(
        &mut self,
        event: ManageDatabasesEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ManageDatabasesEvent::Refresh => self.refresh_catalogue(cx),
            ManageDatabasesEvent::Select(path) => self.select_catalogue(path, cx),
            ManageDatabasesEvent::OpenDatabase(path) => self.open_catalogue_database(path, cx),
            ManageDatabasesEvent::EditCreate(request) => self.edit_create_request(request, cx),
            ManageDatabasesEvent::Create(request) => self.start_database_create(request, cx),
            ManageDatabasesEvent::CancelCreate => self.cancel_database_create(cx),
            ManageDatabasesEvent::Import(path) => self.prompt_database_import(path, cx),
            ManageDatabasesEvent::DropImport(paths) => self.import_dropped(paths, cx),
            ManageDatabasesEvent::Export(path) => self.prompt_database_export(path, cx),
            ManageDatabasesEvent::ExportChosen { database, target } => {
                self.start_database_export(database, target, cx);
            }
            ManageDatabasesEvent::CancelImport => self.cancel_database_import(cx),
            ManageDatabasesEvent::CancelExport => self.cancel_database_export(cx),
            ManageDatabasesEvent::AskRemove(path) => self.ask_remove_database(path, cx),
            ManageDatabasesEvent::ConfirmRemove => self.confirm_remove_database(cx),
            ManageDatabasesEvent::CancelRemove => self.cancel_remove_database(cx),
            ManageDatabasesEvent::AskRename(path) => self.ask_rename_database(path, cx),
            ManageDatabasesEvent::RenameEdited(name) => self.edit_database_rename(name, cx),
            ManageDatabasesEvent::ConfirmRename => self.confirm_rename_database(cx),
            ManageDatabasesEvent::CancelRename => self.cancel_rename_database(cx),
            ManageDatabasesEvent::DismissError => self.dismiss_catalogue_error(cx),
        }
    }

    fn select_catalogue(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.databases.browse.state.catalog.select(&path);
        self.publish_databases(cx);
    }

    fn open_catalogue_database(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.databases.browse.state.catalog.select(&path) {
            self.publish_databases(cx);
        }
        self.set_explorer_database(path.clone(), cx);
        self.show_database_find(path, cx);
    }

    pub(super) fn import_dropped(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let Some(target) = self.catalogue_import_target() else {
            let language = Language::current(cx);
            self.emit_problem(
                Problem::new(
                    tr!(language, "manage.import.no_database").to_owned(),
                    tr!(language, "manage.import"),
                ),
                cx,
            );
            return;
        };
        self.start_database_import(target, paths, cx);
    }

    fn catalogue_import_target(&self) -> Option<PathBuf> {
        let catalog = &self.databases.browse.state.catalog;
        if let Some(path) = catalog
            .selected_entry()
            .filter(|entry| entry.is_usable())
            .map(|entry| entry.path.clone())
        {
            return Some(path);
        }
        let mut usable = catalog
            .entries()
            .iter()
            .filter(|entry| entry.is_usable())
            .map(|entry| entry.path.clone());
        let first = usable.next()?;
        usable.next().is_none().then_some(first)
    }

    fn ask_remove_database(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.databases.browse.state.catalog.ask_remove(&path);
        self.publish_databases(cx);
    }

    fn cancel_remove_database(&mut self, cx: &mut Context<Self>) {
        self.databases.browse.state.catalog.cancel_remove();
        self.publish_databases(cx);
    }

    fn confirm_remove_database(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.databases.browse.state.catalog.confirm_remove() else {
            return;
        };
        let port = Arc::clone(&self.databases.browse.port);
        let path = job.path.clone();
        self.spawn_job(
            cx,
            move || port.remove(&path),
            move |workspace, result, cx| {
                workspace.finish_remove_database(job, result, cx);
            },
        );
    }

    fn finish_remove_database(
        &mut self,
        job: DatabaseRemoveJob,
        result: Result<Result<(), ManageDatabasesError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let result = match result {
            Ok(result) => result,
            Err(failure) => {
                self.report_job_failure(failure, cx);
                Err(ManageDatabasesError::Cancelled)
            }
        };
        if self
            .databases
            .browse
            .state
            .catalog
            .finish_remove(&job, result)
        {
            self.publish_databases(cx);
        }
    }

    fn ask_rename_database(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.databases.browse.state.catalog.ask_rename(&path);
        self.publish_databases(cx);
    }

    fn edit_database_rename(&mut self, name: String, cx: &mut Context<Self>) {
        self.databases.browse.state.catalog.edit_rename(name);
        self.publish_databases(cx);
    }

    fn cancel_rename_database(&mut self, cx: &mut Context<Self>) {
        self.databases.browse.state.catalog.cancel_rename();
        self.publish_databases(cx);
    }

    fn confirm_rename_database(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.databases.browse.state.catalog.confirm_rename() else {
            self.publish_databases(cx);
            return;
        };
        let port = Arc::clone(&self.databases.browse.port);
        let rename = job.rename.clone();
        self.spawn_job(
            cx,
            move || port.rename(&rename),
            move |workspace, result, cx| {
                workspace.finish_rename_database(job, result, cx);
            },
        );
    }

    fn finish_rename_database(
        &mut self,
        job: DatabaseRenameJob,
        result: Result<Result<(), ManageDatabasesError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let result = match result {
            Ok(result) => result,
            Err(failure) => {
                self.report_job_failure(failure, cx);
                Err(ManageDatabasesError::Cancelled)
            }
        };
        if self
            .databases
            .browse
            .state
            .catalog
            .finish_rename(&job, result)
        {
            self.publish_databases(cx);
        }
    }

    fn dismiss_catalogue_error(&mut self, cx: &mut Context<Self>) {
        self.databases.browse.state.catalog.dismiss_error();
        self.publish_databases(cx);
    }
}
