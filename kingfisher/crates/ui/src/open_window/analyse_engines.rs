//! Installed engine list, probing and restarting active analysis.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::analyse_position::{EngineConfig, SearchSettings};
use kingfisher_app::run_engine::{
    EngineBinary, EngineDescription, EngineError, MultiPv, OptionValue,
};
use kingfisher_app::run_jobs::Cancel;

use super::report_problems::{job_failure_problem, prompt_problem, store_write_problem};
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
        self.engines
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
            .filter(|binary| !self.engines.contains_path(binary))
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
                Ok(batch) => workspace.probe_finished(batch, cx),
                Err(failure) => workspace.engine_job_failed(failure, cx),
            },
        );
    }

    fn probe_finished(&mut self, batch: ProbeBatch, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let mut added = false;
        for (_, error) in &batch.errors {
            let problem = crate::analyse_position::engine_error_problem(language, error);
            self.emit_problem(problem, cx);
        }
        for (binary, description) in batch.accepted {
            if self.engines.add_described(binary, &description).is_ok() {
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

    pub(super) fn restart_analysis_with_engines(&mut self, cx: &mut Context<Self>) {
        self.active.analysis = None;
        if let Some(tab_id) = self.active.view_id() {
            self.start_active_analysis(tab_id, cx);
        }
    }

    fn engine_job_failed(&mut self, failure: JobFailure, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
    }

    pub(super) fn persist_engines(&mut self, cx: &mut Context<Self>) {
        let engines = self.engines.clone();
        let choices = Arc::clone(&self.services.workspace.choices);
        self.spawn_job(
            cx,
            move || engines.save(choices.as_ref()),
            |workspace, result, cx| match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(store_write_problem(language, &error), cx);
                }
                Err(failure) => workspace.engine_job_failed(failure, cx),
            },
        );
    }
}

struct ProbeBatch {
    accepted: Vec<(EngineBinary, EngineDescription)>,
    errors: Vec<(EngineBinary, EngineError)>,
}
