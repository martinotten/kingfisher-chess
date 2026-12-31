//! Installed engine list, probing and restarting active analysis.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::analyse_position::{EngineConfig, SearchSettings};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::run_engine::{
    EngineBinary, EngineDescription, EngineError, MultiPv, OptionValue,
};
use kingfisher_app::run_jobs::Cancel;

use super::report_problems::{catalogue_problem, job_failure_problem, prompt_problem};
use super::{JobFailure, Workspace};
use crate::translate_text::{Language, tr};

pub(super) fn settings_of(values: &[OptionValue]) -> SearchSettings {
    let mut settings = SearchSettings::default();
    let mut options = Vec::new();
    for value in values {
        if value.name().eq_ignore_ascii_case("MultiPV") {
            if let OptionValue::Spin { value, .. } = value
                && let Ok(lines) = u16::try_from((*value).max(1))
                && let Some(lines) = MultiPv::new(lines)
            {
                settings.lines = lines;
            }
            continue;
        }
        options.push(value.clone());
    }
    settings.options = options;
    settings
}

impl Workspace {
    pub(super) fn engine_configs(&self) -> Vec<EngineConfig> {
        self.install_flow
            .engines()
            .entries()
            .iter()
            .map(|installed| {
                EngineConfig::named(
                    installed.id().clone(),
                    installed.name(),
                    installed.binary().clone(),
                    settings_of(installed.values()),
                )
            })
            .collect()
    }

    pub(super) fn prompt_install_engine(&mut self, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let title = tr!(language, "analysis.install.title");
        self.prompt_existing_paths(cx, title, |workspace, result, cx| match result {
            Ok(Some(paths)) if !paths.is_empty() => workspace.start_engine_probe(paths, cx),
            Ok(_) => {}
            Err(error) => {
                let language = Language::current(cx);
                workspace.emit_problem(prompt_problem(language, &error), cx);
            }
        });
    }

    fn start_engine_probe(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let candidates: Vec<EngineBinary> = paths
            .into_iter()
            .filter(|path| !path.as_os_str().is_empty())
            .map(EngineBinary::new)
            .filter(|binary| !self.install_flow.engines().contains_path(binary))
            .collect();
        if candidates.is_empty() {
            return;
        }
        let probe = Arc::clone(&self.services.engines.probe);
        self.spawn_job(
            cx,
            move || {
                let mut accepted = Vec::new();
                let mut errors = Vec::new();
                for binary in candidates {
                    match probe.describe(&binary, Cancel::new()) {
                        Ok(description) => accepted.push((binary, description)),
                        Err(error) => errors.push((binary, error)),
                    }
                }
                ProbeBatch { accepted, errors }
            },
            |workspace, result, cx| match result {
                Ok(batch) => workspace.file_probe_finished(batch, cx),
                Err(failure) => workspace.engine_job_failed(failure, cx),
            },
        );
    }

    fn file_probe_finished(&mut self, batch: ProbeBatch, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let mut added = false;
        for (_, error) in &batch.errors {
            let problem = crate::analyse_position::engine_error_problem(language, error);
            self.emit_problem(problem, cx);
        }
        for (binary, description) in batch.accepted {
            if self
                .install_flow
                .engines_mut()
                .add_described(binary, &description)
                .is_ok()
            {
                added = true;
            }
        }
        if added {
            self.persist_engines(cx);
            self.restart_analysis_with_engines(cx);
        }
        self.sync_install_engine(cx);
        cx.notify();
    }

    pub(super) fn stop_current_analysis(&mut self) {
        if let Some(active) = self.active.analysis.take() {
            let stopped = active.control.shutdown();
            drop(active);
            self.active.remember_analysis_stop(stopped);
        }
    }

    pub(super) fn clear_panel_analysis(&mut self) {
        if let Some(active) = self.active.clear() {
            let stopped = active.control.shutdown();
            drop(active);
            self.active.remember_analysis_stop(stopped);
        }
    }

    pub(super) fn clear_panel_for(&mut self, tab_id: TabId) {
        if let Some(active) = self.active.clear_for(tab_id) {
            let stopped = active.control.shutdown();
            drop(active);
            self.active.remember_analysis_stop(stopped);
        }
    }

    pub(super) fn restart_analysis_with_engines(&mut self, cx: &mut Context<Self>) {
        self.stop_current_analysis();
        if let Some(tab_id) = self.active.view_id() {
            self.start_active_analysis(tab_id, cx);
        }
    }

    pub(super) fn remove_engine(
        &mut self,
        id: &kingfisher_app::run_engine::EngineId,
        cx: &mut Context<Self>,
    ) {
        let managed_folder = self
            .install_flow
            .engines()
            .entries()
            .iter()
            .find(|engine| engine.id() == id)
            .and_then(|engine| engine.managed_folder().map(Path::to_path_buf));
        if !self.install_flow.engines_mut().remove(id) {
            return;
        }
        self.persist_engines(cx);
        self.stop_current_analysis();
        let stopped = self.active.take_analysis_stops();
        if let Some(tab_id) = self.active.view_id() {
            self.start_active_analysis(tab_id, cx);
        }
        self.sync_install_engine(cx);
        if let Some(folder) = managed_folder {
            self.trash_engine_after_analysis(folder, stopped, cx);
        }
    }

    fn trash_engine_after_analysis(
        &mut self,
        folder: PathBuf,
        stopped: Option<futures_util::future::BoxFuture<'static, ()>>,
        cx: &mut Context<Self>,
    ) {
        let Some(stopped) = stopped else {
            self.trash_engine_files(folder, cx);
            return;
        };
        let weak = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            stopped.await;
            drop(weak.update(cx, |workspace, cx| {
                workspace.trash_engine_files(folder, cx);
            }));
        })
        .detach();
    }

    fn trash_engine_files(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let downloads = Arc::clone(&self.services.engines.downloads);
        self.spawn_job(
            cx,
            move || downloads.trash_engine_folder(&folder),
            |workspace, result, cx| match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(catalogue_problem(language, &error), cx);
                }
                Err(failure) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(job_failure_problem(language, failure), cx);
                }
            },
        );
    }

    fn engine_job_failed(&mut self, failure: JobFailure, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
    }

    pub(super) fn persist_engines(&mut self, cx: &mut Context<Self>) {
        if let Some(write) = self.install_flow.request_save() {
            self.start_engine_write(write, cx);
        }
    }
}

struct ProbeBatch {
    accepted: Vec<(EngineBinary, EngineDescription)>,
    errors: Vec<(EngineBinary, EngineError)>,
}
