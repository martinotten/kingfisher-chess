//! Connecting the Engines page to the install_engine flow and its jobs.

mod run_install_jobs;

use gpui::Context;
use kingfisher_app::install_engine::{EngineEntry, InstalledEngineError};
use kingfisher_app::run_engine::EngineId;
use kingfisher_app::run_jobs::Cancel;
use std::sync::Arc;

use super::describe_activity::EngineListing;
use super::report_problems::{catalogue_problem, install_failure_problem, job_failure_problem};
use super::{InstallEngineEvent, InstallEngineState, Workspace};
use crate::install_engine::{CatalogueView, DownloadView, EngineRow};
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

fn entry_title(entry: &EngineEntry) -> String {
    if entry.version.is_empty() {
        entry.name.clone()
    } else {
        format!("{} {}", entry.name, entry.version)
    }
}

impl Workspace {
    pub(super) fn sync_install_engine(&mut self, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let reader = Arc::clone(&self.services.game.reader);
        let is_file = |path: &std::path::Path| reader.is_file(path);
        let engines = self
            .install_flow
            .engines()
            .entries()
            .iter()
            .map(|engine| EngineRow {
                engine: engine.clone(),
                missing: engine.path_missing(&is_file),
            })
            .collect();
        let entries = self.install_flow.catalogue().to_vec();
        let installed = entries
            .iter()
            .map(|entry| self.install_flow.engines().is_installed(entry))
            .collect();
        let catalogue = CatalogueView {
            entries,
            installed,
            loading: self.install_flow.catalogue_loading(),
            loaded: self.install_flow.catalogue_loaded(),
            failure: self
                .install_flow
                .catalogue_failure()
                .map(|error| catalogue_problem(language, error)),
        };
        let download = self.download_view(language);
        let state = InstallEngineState {
            engines,
            network_allowed: self.services.engines.permission.enabled(),
            catalogue,
            download,
            failure: None,
            notice: None,
        };
        self.install_view
            .update(cx, |view, cx| view.set_state(state, cx));
    }

    fn download_view(&self, language: Language) -> Option<DownloadView> {
        if let Some(job) = self.install_flow.download() {
            return Some(DownloadView {
                name: entry_title(&job.entry),
                received: job.received,
                total: job.total,
                active: true,
                failure: None,
                message: (job.phase == kingfisher_app::install_engine::DownloadPhase::Probing)
                    .then(|| tr!(language, "engines.download.installing").to_owned()),
            });
        }
        let report = self.install_flow.report()?;
        let name = entry_title(&report.entry);
        let mut view = DownloadView {
            name: name.clone(),
            received: report.bytes,
            total: None,
            active: false,
            failure: None,
            message: None,
        };
        match &report.outcome {
            kingfisher_app::install_engine::DownloadOutcome::Installed(_) => {
                view.message = Some(tr_args!(
                    language,
                    "engines.download.done",
                    "name" => name,
                    "received" => report.bytes.to_string()
                ));
            }
            kingfisher_app::install_engine::DownloadOutcome::Cancelled => {
                view.message = Some(tr!(language, "engines.download.cancelled").to_owned());
            }
            kingfisher_app::install_engine::DownloadOutcome::Failed(failure) => {
                view.failure = Some(install_failure_problem(language, failure));
            }
        }
        Some(view)
    }

    pub(super) fn on_install_engine_event(
        &mut self,
        event: InstallEngineEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            InstallEngineEvent::AddFromFile => self.prompt_install_engine(cx),
            InstallEngineEvent::Refresh => self.sync_install_engine(cx),
            InstallEngineEvent::Remove(id) => self.remove_engine(&id, cx),
            InstallEngineEvent::Rename { id, name } => {
                let result = self.install_flow.engines_mut().rename(&id, &name);
                self.apply_engine_change(result, cx);
            }
            InstallEngineEvent::SetOption { id, value } => {
                let result = self.install_flow.engines_mut().set_option(&id, value);
                self.apply_engine_change(result, cx);
            }
            InstallEngineEvent::ResetOption { id, name } => {
                let result = self.install_flow.engines_mut().reset_option(&id, &name);
                self.apply_engine_change(result, cx);
            }
            InstallEngineEvent::ResetOptions(id) => {
                let result = self.install_flow.engines_mut().reset_options(&id);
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
            InstallEngineEvent::CancelDownload => self.cancel_download(cx),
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

    pub(super) fn engines_changed(&mut self, cx: &mut Context<Self>) {
        self.persist_engines(cx);
        self.restart_analysis_with_engines(cx);
        self.notify_activities_engines(cx);
        self.sync_install_engine(cx);
    }

    pub(super) fn notify_activities_engines(&mut self, cx: &mut Context<Self>) {
        self.publish_reviews(cx);
        let engines: Vec<EngineListing> = self
            .install_flow
            .engines()
            .entries()
            .iter()
            .map(|engine| EngineListing {
                name: engine.name().to_owned(),
                binary: engine.binary().clone(),
            })
            .collect();
        let ids: Vec<kingfisher_app::arrange_tabs::TabId> =
            self.activities.keys().copied().collect();
        for tab_id in ids {
            self.notify_activity_engines(tab_id, &engines, cx);
        }
    }

    fn notify_activity_engines(
        &mut self,
        tab_id: kingfisher_app::arrange_tabs::TabId,
        engines: &[EngineListing],
        cx: &mut Context<Self>,
    ) {
        let visible = self.tabs.active() == Some(tab_id) && self.pages.page() == super::Page::Board;
        let Some(activity) = self.activities.get_mut(&tab_id) else {
            return;
        };
        activity.engines_changed(engines, cx);
        if visible {
            activity.shown(cx);
        }
    }

    fn press_engine_button(&mut self, id: &EngineId, name: &str, cx: &mut Context<Self>) {
        let Some(engine) = self
            .install_flow
            .engines()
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

    pub(super) fn set_network_allowed(&mut self, allowed: bool, cx: &mut Context<Self>) {
        let permission = Arc::clone(&self.services.engines.permission);
        permission.set(allowed);
        let cleanup = if allowed {
            None
        } else {
            self.install_flow.cancel_for_permission()
        };
        if let Some(download) = cleanup {
            self.discard_engine_files(download, cx);
        }
        self.save_permission_in_order(allowed, cx);
        self.sync_install_engine(cx);
    }
}
