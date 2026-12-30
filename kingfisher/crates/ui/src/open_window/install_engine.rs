//! Connecting the Engines page to the install_engine flow and its jobs.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::Context;
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::install_engine::{
    DownloadReceipt, EngineEntry, EngineError as CatalogueError, InstalledEngineError,
};
use kingfisher_app::run_engine::EngineId;
use kingfisher_app::run_jobs::Cancel;

use super::report_problems::{catalogue_problem, job_failure_problem, store_write_problem};
use super::{DownloadView, InstallEngineEvent, InstallEngineState, JobFailure, Workspace};
use crate::install_engine::EngineRow;
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

pub(super) fn installed_error_problem(language: Language, error: &InstalledEngineError) -> Problem {
    let message = match error {
        InstalledEngineError::EmptyPath => tr!(language, "engines.error.empty_path").to_owned(),
        InstalledEngineError::MissingName => tr!(language, "engines.error.missing_name").to_owned(),
        InstalledEngineError::DuplicatePath => tr!(language, "engines.error.duplicate").to_owned(),
        InstalledEngineError::UnknownEngine => tr!(language, "engines.error.unknown").to_owned(),
        InstalledEngineError::UnknownOption { name } => tr_args!(
            language,
            "engines.error.unknown_option",
            "name" => name.clone()
        ),
        InstalledEngineError::InvalidOptionValue { name, .. } => tr_args!(
            language,
            "engines.error.invalid_value",
            "name" => name.clone()
        ),
    };
    Problem::new(message, tr!(language, "engines.error.action"))
}

impl Workspace {
    pub(super) fn sync_install_engine(&mut self, cx: &mut Context<Self>) {
        let reader = Arc::clone(&self.services.game.reader);
        let is_file = |path: &std::path::Path| reader.is_file(path);
        let engines = self
            .engines
            .entries()
            .iter()
            .map(|engine| EngineRow {
                engine: engine.clone(),
                missing: engine.path_missing(&is_file),
            })
            .collect();
        let state = InstallEngineState {
            engines,
            network_allowed: self.services.engines.permission.enabled(),
            catalogue: self.catalogue.clone(),
            download: self.download.clone(),
            failure: None,
            notice: None,
        };
        self.install_view
            .update(cx, |view, cx| view.set_state(state, cx));
    }

    pub(super) fn on_install_engine_event(
        &mut self,
        event: InstallEngineEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            InstallEngineEvent::AddFromFile => self.prompt_install_engine(cx),
            InstallEngineEvent::Refresh => self.sync_install_engine(cx),
            InstallEngineEvent::Remove(id) => {
                if self.engines.remove(&id) {
                    self.engines_changed(cx);
                }
            }
            InstallEngineEvent::Rename { id, name } => {
                let result = self.engines.rename(&id, &name);
                self.apply_engine_change(result, cx);
            }
            InstallEngineEvent::SetOption { id, value } => {
                let result = self.engines.set_option(&id, value);
                self.apply_engine_change(result, cx);
            }
            InstallEngineEvent::ResetOption { id, name } => {
                let result = self.engines.reset_option(&id, &name);
                self.apply_engine_change(result, cx);
            }
            InstallEngineEvent::ResetOptions(id) => {
                let result = self.engines.reset_options(&id);
                self.apply_engine_change(result, cx);
            }
            InstallEngineEvent::PressButton { id, name } => {
                self.press_engine_button(&id, &name, cx);
            }
            InstallEngineEvent::SetNetworkAllowed(allowed) => {
                self.set_network_allowed(allowed, cx);
            }
            InstallEngineEvent::LoadCatalogue => self.load_engine_catalogue(cx),
            InstallEngineEvent::Download(index) => self.download_catalogue_entry(index, cx),
            InstallEngineEvent::CancelDownload => {
                if let Some(cancel) = self.download_cancel.take() {
                    cancel.cancel();
                }
            }
        }
    }

    fn apply_engine_change(
        &mut self,
        result: Result<(), InstalledEngineError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(()) => self.engines_changed(cx),
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(installed_error_problem(language, &error), cx);
            }
        }
    }

    fn engines_changed(&mut self, cx: &mut Context<Self>) {
        self.persist_engines(cx);
        self.restart_analysis_with_engines(cx);
        self.sync_install_engine(cx);
    }

    fn press_engine_button(&mut self, id: &EngineId, name: &str, cx: &mut Context<Self>) {
        let Some(engine) = self
            .engines
            .entries()
            .iter()
            .find(|engine| engine.id() == id)
        else {
            return;
        };
        let binary = engine.binary().clone();
        let option = name.to_owned();
        let probe = Arc::clone(&self.services.engines.probe);
        self.spawn_job(
            cx,
            move || probe.press_option(&binary, &option, Cancel::new()),
            |workspace, result, cx| match result {
                Ok(Ok(())) => workspace.sync_install_engine(cx),
                Ok(Err(error)) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(
                        crate::analyse_position::engine_error_problem(language, &error),
                        cx,
                    );
                }
                Err(failure) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(job_failure_problem(language, failure), cx);
                }
            },
        );
    }

    fn set_network_allowed(&mut self, allowed: bool, cx: &mut Context<Self>) {
        let permission = Arc::clone(&self.services.engines.permission);
        permission.set(allowed);
        if !allowed && let Some(cancel) = self.download_cancel.take() {
            cancel.cancel();
        }
        let choices = Arc::clone(&self.services.workspace.choices);
        let saved = Arc::clone(&permission);
        self.spawn_job(
            cx,
            move || saved.save(choices.as_ref()),
            |workspace, result, cx| match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(store_write_problem(language, &error), cx);
                }
                Err(failure) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(job_failure_problem(language, failure), cx);
                }
            },
        );
        self.sync_install_engine(cx);
    }

    fn load_engine_catalogue(&mut self, cx: &mut Context<Self>) {
        if !self.services.engines.permission.enabled() {
            let language = Language::current(cx);
            let error = CatalogueError::Request(RequestError::NotAllowed);
            self.emit_problem(catalogue_problem(language, &error), cx);
            return;
        }
        if self.catalogue.loading {
            return;
        }
        self.catalogue.loading = true;
        self.catalogue.loaded = true;
        self.catalogue.failure = None;
        let cancel = Cancel::new();
        self.catalogue_cancel = Some(cancel.clone());
        self.sync_install_engine(cx);
        let downloads = Arc::clone(&self.services.engines.downloads);
        let target = self.services.engines.target.clone();
        self.spawn_job(
            cx,
            move || downloads.list_catalogue(&target, cancel),
            |workspace, result, cx| workspace.catalogue_finished(result, cx),
        );
    }

    fn catalogue_finished(
        &mut self,
        result: Result<Result<Vec<EngineEntry>, CatalogueError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        self.catalogue_cancel = None;
        self.catalogue.loading = false;
        let language = Language::current(cx);
        match result {
            Ok(Ok(entries)) => {
                self.catalogue.entries = entries;
                self.catalogue.failure = None;
            }
            Ok(Err(error)) => {
                if !matches!(error, CatalogueError::Request(RequestError::Cancelled)) {
                    let problem = catalogue_problem(language, &error);
                    self.emit_problem(problem.clone(), cx);
                    self.catalogue.failure = Some(problem);
                }
            }
            Err(failure) => {
                let problem = job_failure_problem(language, failure);
                self.emit_problem(problem.clone(), cx);
                self.catalogue.failure = Some(problem);
            }
        }
        self.sync_install_engine(cx);
    }

    fn download_catalogue_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.services.engines.permission.enabled() {
            let language = Language::current(cx);
            let error = CatalogueError::Request(RequestError::NotAllowed);
            self.emit_problem(catalogue_problem(language, &error), cx);
            return;
        }
        if self
            .download
            .as_ref()
            .is_some_and(|download| download.active)
        {
            return;
        }
        let Some(entry) = self.catalogue.entries.get(index).cloned() else {
            return;
        };
        let title = if entry.version.is_empty() {
            entry.name.clone()
        } else {
            format!("{} {}", entry.name, entry.version)
        };
        let cancel = Cancel::new();
        let received = Arc::new(AtomicU64::new(0));
        self.download_cancel = Some(cancel.clone());
        self.download_received = Arc::clone(&received);
        self.download = Some(DownloadView::active(title, entry.download_size));
        self.sync_install_engine(cx);
        let downloads = Arc::clone(&self.services.engines.downloads);
        self.spawn_job(
            cx,
            move || {
                let progress = Arc::clone(&received);
                let update = Arc::new(move |bytes: u64| {
                    progress.store(bytes, Ordering::SeqCst);
                });
                downloads.download_archive(&entry, update, cancel)
            },
            |workspace, result, cx| workspace.download_finished(result, cx),
        );
        self.spawn_download_poll(cx);
    }

    fn spawn_download_poll(&mut self, cx: &mut Context<Self>) {
        self.download_poll = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            while weak
                .update(cx, |workspace, cx| workspace.tick_download(cx))
                .unwrap_or(false)
            {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        }));
    }

    fn tick_download(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(download) = self.download.as_mut() else {
            return false;
        };
        if !download.active {
            return false;
        }
        let received = self.download_received.load(Ordering::SeqCst);
        if received != download.received {
            download.received = received;
            self.sync_install_engine(cx);
        }
        true
    }

    fn download_finished(
        &mut self,
        result: Result<Result<DownloadReceipt, CatalogueError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        self.download_cancel = None;
        let language = Language::current(cx);
        let Some(download) = self.download.as_mut() else {
            return;
        };
        download.active = false;
        match result {
            Ok(Ok(receipt)) => {
                download.received = receipt.bytes;
                download.failure = None;
                download.message = Some(tr_args!(
                    language,
                    "engines.download.done",
                    "name" => download.name.clone(),
                    "received" => receipt.bytes.to_string()
                ));
            }
            Ok(Err(CatalogueError::Request(RequestError::Cancelled))) => {
                download.failure = None;
                download.message = Some(tr!(language, "engines.download.cancelled").to_owned());
            }
            Ok(Err(error)) => {
                download.failure = Some(catalogue_problem(language, &error));
            }
            Err(failure) => {
                download.failure = Some(job_failure_problem(language, failure));
            }
        }
        self.sync_install_engine(cx);
    }
}
