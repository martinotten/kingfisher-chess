//! Background catalogue, download and probe jobs of the Engines page.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use gpui::{AsyncApp, Context, WeakEntity};
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::install_engine::{
    DownloadStartError, DownloadStep, DownloadedEngine, EngineEntry, EngineError as CatalogueError,
};

use super::super::report_problems::{
    catalogue_problem, install_failure_problem, job_failure_problem,
};
use super::super::{JobFailure, Workspace};
use crate::translate_text::Language;

async fn forward_download_progress(
    weak: WeakEntity<Workspace>,
    mut receiver: futures_channel::mpsc::UnboundedReceiver<(u64, u64)>,
    cx: &mut AsyncApp,
) {
    while let Some((job_id, bytes)) = receiver.next().await {
        drop(weak.update(cx, |workspace, cx| {
            workspace.report_download_progress(job_id, bytes, cx);
        }));
    }
}

impl Workspace {
    pub(super) fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if let Some(download) = self.install_flow.cancel_download() {
            self.discard_engine_files(download, cx);
        }
        self.sync_install_engine(cx);
    }

    pub(super) fn load_engine_catalogue(&mut self, cx: &mut Context<Self>) {
        if self.install_flow.catalogue_loading() {
            return;
        }
        let allowed = self.services.engines.permission.enabled();
        let (job, cancel) = match self.install_flow.start_catalogue(allowed) {
            Ok(started) => started,
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(catalogue_problem(language, &error), cx);
                return;
            }
        };
        let downloads = Arc::clone(&self.services.engines.downloads);
        let target = self.services.engines.target.clone();
        self.sync_install_engine(cx);
        self.spawn_job(
            cx,
            move || downloads.list_catalogue(&target, cancel),
            move |workspace, result, cx| workspace.catalogue_finished(job, result, cx),
        );
    }

    pub(super) fn catalogue_finished(
        &mut self,
        job: u64,
        result: Result<Result<Vec<EngineEntry>, CatalogueError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        match result {
            Ok(inner) => {
                let Some(outcome) = self.install_flow.finish_catalogue(job, inner) else {
                    return;
                };
                if let Err(error) = outcome
                    && !matches!(error, CatalogueError::Request(RequestError::Cancelled))
                {
                    self.emit_problem(catalogue_problem(language, &error), cx);
                }
            }
            Err(failure) => {
                if self.install_flow.abandon_catalogue(job) {
                    self.emit_problem(job_failure_problem(language, failure), cx);
                }
            }
        }
        self.sync_install_engine(cx);
    }

    pub(super) fn download_catalogue_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        let allowed = self.services.engines.permission.enabled();
        let job = match self.install_flow.start_download(allowed, index) {
            Ok(job) => job,
            Err(DownloadStartError::Busy | DownloadStartError::MissingEntry) => return,
            Err(DownloadStartError::NotAllowed) => {
                let language = Language::current(cx);
                let error = CatalogueError::Request(RequestError::NotAllowed);
                self.emit_problem(catalogue_problem(language, &error), cx);
                return;
            }
        };
        self.spawn_engine_download(&job, cx);
    }

    pub(super) fn spawn_engine_download(
        &mut self,
        job: &kingfisher_app::install_engine::DownloadJob,
        cx: &mut Context<Self>,
    ) {
        self.sync_install_engine(cx);
        let downloads = Arc::clone(&self.services.engines.downloads);
        let entry = job.entry.clone();
        let cancel = job.cancel.clone();
        let id = job.id;
        let (sender, receiver) = futures_channel::mpsc::unbounded();
        let last: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        let progress = Arc::new(move |bytes: u64| {
            let mut last_sent = last
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = Instant::now();
            if last_sent.is_some_and(|last| now.duration_since(last) < Duration::from_millis(100)) {
                return;
            }
            *last_sent = Some(now);
            drop(sender.unbounded_send((id, bytes)));
        });
        let weak = cx.weak_entity();
        cx.spawn(async move |_, cx| forward_download_progress(weak, receiver, cx).await)
            .detach();
        self.spawn_job(
            cx,
            move || downloads.download_engine(&entry, progress, cancel),
            move |workspace, result, cx| workspace.download_finished(id, result, cx),
        );
    }

    pub(super) fn download_finished(
        &mut self,
        id: u64,
        result: Result<Result<DownloadedEngine, CatalogueError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let step = match result {
            Ok(inner) => self.install_flow.finish_download(id, inner),
            Err(failure) => {
                if self.install_flow.interrupt_download(id) {
                    let language = Language::current(cx);
                    self.emit_problem(job_failure_problem(language, failure), cx);
                }
                None
            }
        };
        match step {
            Some(DownloadStep::Probe { job, binary, .. }) => {
                self.start_installed_probe(*job, binary, cx);
            }
            Some(DownloadStep::Discard(downloaded)) => {
                self.discard_engine_files(downloaded, cx);
            }
            Some(DownloadStep::Failed(_)) | Some(DownloadStep::Cancelled) | None => {}
        }
        self.sync_install_engine(cx);
    }

    pub(super) fn start_installed_probe(
        &mut self,
        job: kingfisher_app::install_engine::DownloadJob,
        binary: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let probe = Arc::clone(&self.services.engines.probe);
        let id = job.id;
        let cancel = job.cancel;
        self.spawn_job(
            cx,
            move || {
                let binary = kingfisher_app::run_engine::EngineBinary::new(binary);
                probe.describe(&binary, cancel)
            },
            move |workspace, result, cx| workspace.probe_finished(id, result, cx),
        );
    }

    pub(super) fn probe_finished(
        &mut self,
        id: u64,
        result: Result<
            Result<
                kingfisher_app::run_engine::EngineDescription,
                kingfisher_app::run_engine::EngineError,
            >,
            JobFailure,
        >,
        cx: &mut Context<Self>,
    ) {
        let outcome = match result {
            Ok(inner) => self.install_flow.finish_probe(id, inner),
            Err(failure) => {
                let Some(download) = self.install_flow.interrupt_probe(id) else {
                    self.sync_install_engine(cx);
                    return;
                };
                self.discard_engine_files(download, cx);
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
                None
            }
        };
        if let Some(probe_result) = outcome {
            match probe_result.result {
                Ok(_) => {
                    self.persist_engines(cx);
                    self.restart_analysis_with_engines(cx);
                }
                Err(failure) => {
                    let language = Language::current(cx);
                    self.emit_problem(install_failure_problem(language, &failure), cx);
                }
            }
            if let Some(download) = probe_result.cleanup {
                self.discard_engine_files(download, cx);
            }
        }
        self.sync_install_engine(cx);
    }

    fn report_download_progress(&mut self, job_id: u64, bytes: u64, cx: &mut Context<Self>) {
        if self.install_flow.report_progress(job_id, bytes) {
            self.sync_install_engine(cx);
        }
    }

    pub(super) fn discard_engine_files(
        &mut self,
        download: DownloadedEngine,
        cx: &mut Context<Self>,
    ) {
        let downloads = Arc::clone(&self.services.engines.downloads);
        self.spawn_job(
            cx,
            move || downloads.discard_download(&download),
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
}
