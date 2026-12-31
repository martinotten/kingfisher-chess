#![allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::redundant_clone,
    clippy::too_many_lines,
    reason = "tests script hostile archives and assert many flow results in one place"
)]

//! Flow tests for catalogue jobs, downloads, probing and ordered saves.

use super::super::error::EngineError;
use super::super::install_engines::InstalledEngines;
use super::super::parse_catalog::EngineEntry;
use std::path::PathBuf;

use super::describe_download::{
    DownloadOutcome, DownloadPhase, DownloadStartError, DownloadStep, DownloadedEngine,
    InstallEngineFlow, InstallFailure,
};
use crate::allow_network::RequestError;
use crate::remember_choice::Next;
use crate::run_engine::{EngineBinary, EngineDescription, EngineError as ProbeError};

fn entry(name: &str, path: &str) -> EngineEntry {
    EngineEntry {
        name: name.to_owned(),
        version: "1".to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: format!("https://example.test/{name}.tar"),
        path: path.to_owned(),
        elo: None,
        download_size: Some(50),
        checksum: None,
    }
}

fn description(name: &str) -> EngineDescription {
    EngineDescription {
        name: name.to_owned(),
        author: "Author".to_owned(),
        options: Vec::new(),
    }
}

fn loaded_flow(entries: Vec<EngineEntry>) -> InstallEngineFlow {
    let mut flow = InstallEngineFlow::new(InstalledEngines::default());
    let (job, _cancel) = flow.start_catalogue(true).expect("start catalogue");
    let result = flow.finish_catalogue(job, Ok(entries));
    assert!(result.is_some());
    flow
}

#[test]
fn catalogue_jobs_ignore_stale_and_cancelled_results() {
    let mut flow = InstallEngineFlow::new(InstalledEngines::default());
    assert!(matches!(
        flow.start_catalogue(false),
        Err(EngineError::Request(RequestError::NotAllowed))
    ));
    let (first, first_cancel) = flow.start_catalogue(true).expect("start first");
    let (second, second_cancel) = flow.start_catalogue(true).expect("start second");
    assert!(first_cancel.is_cancelled());
    assert!(!second_cancel.is_cancelled());
    assert!(flow.catalogue_loading());
    assert!(flow.catalogue_loaded());
    assert!(
        flow.finish_catalogue(first, Ok(vec![entry("First", "first")]))
            .is_none()
    );
    assert!(flow.catalogue().is_empty());
    assert!(flow.is_current_catalogue(second));
    assert!(
        flow.finish_catalogue(second, Ok(vec![entry("Second", "second")]))
            .is_some()
    );
    assert!(!flow.catalogue_loading());
    assert_eq!(flow.catalogue()[0].name, "Second");
    let (third, third_cancel) = flow.start_catalogue(true).expect("start third");
    assert!(flow.cancel_catalogue());
    assert!(third_cancel.is_cancelled());
    assert!(!flow.cancel_catalogue());
    assert!(!flow.is_current_catalogue(third));
    assert!(
        flow.finish_catalogue(third, Ok(vec![entry("Third", "third")]))
            .is_none()
    );
    assert_eq!(flow.catalogue()[0].name, "Second");
    let (fourth, _) = flow.start_catalogue(true).expect("start fourth");
    assert!(flow.abandon_catalogue(fourth));
    assert!(!flow.abandon_catalogue(fourth));
    assert_eq!(flow.catalogue_failure(), Some(&EngineError::Interrupted));
    let (fifth, _) = flow.start_catalogue(true).expect("start fifth");
    assert!(
        flow.finish_catalogue(fifth, Err(EngineError::Storage))
            .is_some()
    );
    assert_eq!(flow.catalogue_failure(), Some(&EngineError::Storage));
    let (sixth, _) = flow.start_catalogue(true).expect("start sixth");
    assert!(
        flow.finish_catalogue(sixth, Err(EngineError::Request(RequestError::Cancelled)))
            .is_some()
    );
    assert_eq!(flow.catalogue_failure(), None);
}

#[test]
fn downloads_guard_permission_busy_and_missing_entries_and_report_progress() {
    let mut flow = loaded_flow(vec![entry("Engine", "engine")]);
    assert_eq!(
        flow.start_download(false, 0).unwrap_err(),
        DownloadStartError::NotAllowed
    );
    assert_eq!(
        flow.start_download(true, 4).unwrap_err(),
        DownloadStartError::MissingEntry
    );
    let job = flow.start_download(true, 0).expect("start");
    assert_eq!(job.id, 2);
    assert_eq!(job.phase, DownloadPhase::Downloading);
    assert_eq!(job.total, Some(50));
    assert_eq!(
        flow.start_download(true, 0).unwrap_err(),
        DownloadStartError::Busy
    );
    assert!(!flow.report_progress(job.id + 1, 10));
    assert!(flow.report_progress(job.id, 10));
    assert!(!flow.report_progress(job.id, 10));
    assert_eq!(flow.download().expect("active").received, 10);
    assert!(flow.cancel_download().is_none());
    let job = flow.start_download(true, 0).expect("start second");
    assert!(flow.cancel_download().is_none());
    assert!(job.cancel.is_cancelled());
    let report = flow.report().expect("report");
    assert_eq!(report.outcome, DownloadOutcome::Cancelled);
    assert_eq!(report.bytes, 0);
}

#[test]
fn a_finished_download_is_probed_and_added_to_the_engine_list() {
    let mut flow = loaded_flow(vec![entry("Engine", "engine")]);
    let job = flow.start_download(true, 0).expect("start");
    flow.report_progress(job.id, 7);
    let binary = PathBuf::from("/engines/engine");
    let step = flow
        .finish_download(job.id, Ok(DownloadedEngine::new(binary.clone(), 5)))
        .expect("probe step");
    let (probe_job, probed_binary, downloaded) = match step {
        DownloadStep::Probe {
            job,
            binary,
            downloaded,
        } => (job, binary, downloaded),
        other => panic!("unexpected step: {other:?}"),
    };
    assert_eq!(probe_job.phase, DownloadPhase::Probing);
    assert_eq!(probed_binary, binary);
    assert_eq!(downloaded.binary, binary);
    assert_eq!(downloaded.bytes, 5);
    assert!(matches!(
        flow.finish_download(job.id, Ok(DownloadedEngine::new(binary.clone(), 5))),
        Some(DownloadStep::Discard(downloaded)) if downloaded.binary == binary
    ));
    assert!(!flow.report_progress(job.id, 99));
    let outcome = flow
        .finish_probe(job.id, Ok(description("Stockfish")))
        .expect("probe result");
    assert!(outcome.cleanup.is_none());
    let engine = outcome.result.expect("installed engine");
    assert_eq!(engine.name(), "Stockfish");
    assert!(flow.download().is_none());
    assert_eq!(flow.engines().entries().len(), 1);
    let report = flow.report().expect("report");
    assert_eq!(report.bytes, 5);
    assert_eq!(report.outcome, DownloadOutcome::Installed(engine));
    assert!(
        flow.finish_probe(job.id, Ok(description("Again")))
            .is_none()
    );
}

#[test]
fn failed_downloads_probes_and_interrupted_jobs_report_and_clean_up() {
    let mut flow = loaded_flow(vec![entry("Engine", "engine")]);
    let job = flow.start_download(true, 0).expect("start");
    let step = flow.finish_download(job.id, Err(EngineError::Storage));
    assert!(matches!(
        step,
        Some(DownloadStep::Failed(InstallFailure::Download(
            EngineError::Storage
        )))
    ));
    assert!(flow.download().is_none());
    assert!(matches!(
        flow.report().map(|report| &report.outcome),
        Some(DownloadOutcome::Failed(InstallFailure::Download(
            EngineError::Storage
        )))
    ));
    let job = flow.start_download(true, 0).expect("start cancel");
    let step = flow.finish_download(job.id, Err(EngineError::Request(RequestError::Cancelled)));
    assert!(matches!(step, Some(DownloadStep::Cancelled)));
    let job = flow.start_download(true, 0).expect("start interrupt");
    assert!(!flow.interrupt_download(job.id + 1));
    assert!(flow.download().is_some());
    assert!(flow.interrupt_download(job.id));
    assert!(matches!(
        flow.report().map(|report| &report.outcome),
        Some(DownloadOutcome::Failed(InstallFailure::Interrupted))
    ));
    let job = flow.start_download(true, 0).expect("start probe");
    let binary = PathBuf::from("/engines/probe");
    flow.finish_download(job.id, Ok(DownloadedEngine::new(binary, 5)));
    let outcome = flow
        .finish_probe(job.id, Err(ProbeError::NotAnEngine))
        .expect("probe failure");
    assert!(matches!(
        outcome.result,
        Err(InstallFailure::Probe(ProbeError::NotAnEngine))
    ));
    let cleanup = outcome.cleanup.expect("cleanup");
    assert_eq!(cleanup.cleanup_path(), PathBuf::from("/engines/probe"));
    assert!(!cleanup.cleanup_is_dir());
    let job = flow.start_download(true, 0).expect("start probe interrupt");
    flow.finish_download(
        job.id,
        Ok(DownloadedEngine::new(PathBuf::from("/tmp/x"), 2)),
    );
    assert!(flow.interrupt_probe(job.id + 1).is_none());
    assert!(flow.interrupt_probe(job.id).is_some());
    flow.engines_mut()
        .add(EngineBinary::new("/engines/engine"), "Existing")
        .expect("existing");
    let job = flow.start_download(true, 0).expect("start duplicate");
    flow.finish_download(
        job.id,
        Ok(DownloadedEngine::new(PathBuf::from("/engines/engine"), 5)),
    );
    let outcome = flow
        .finish_probe(job.id, Ok(description("Duplicate")))
        .expect("duplicate result");
    assert!(matches!(outcome.result, Err(InstallFailure::Install(_))));
    assert!(outcome.cleanup.is_some());
}

#[test]
fn engine_saves_are_ordered_and_keep_the_newest_failed_value() {
    let mut flow = InstallEngineFlow::new(InstalledEngines::default());
    let first = flow.request_save().expect("first write");
    assert!(flow.request_save().is_none());
    flow.engines_mut()
        .add(EngineBinary::new("/engines/a"), "A")
        .expect("add");
    assert!(flow.request_save().is_none());
    assert!(!flow.save_settled());
    assert!(matches!(flow.save_finished(true), Next::Write(_)));
    assert!(!flow.save_settled());
    assert!(matches!(flow.save_finished(true), Next::Done));
    assert!(flow.save_settled());
    let _ = first;
    let _ = flow.request_save().expect("write again");
    let failed = flow.save_finished(false);
    assert!(matches!(failed, Next::Failed(value) if value.entries().len() == 1));
    assert!(flow.save_settled());
    assert!(flow.retry_save().is_some());
}

#[test]
fn stale_download_and_probe_results_are_dropped_after_cancel_and_restart() {
    let mut flow = loaded_flow(vec![entry("Engine", "engine")]);
    let first = flow.start_download(true, 0).expect("first");
    assert!(!flow.interrupt_download(first.id + 50));
    let cleanup = flow.cancel_download();
    assert!(cleanup.is_none());
    assert!(!flow.interrupt_download(first.id));
    let second = flow.start_download(true, 0).expect("second");
    assert_ne!(first.id, second.id);
    assert!(!flow.report_progress(first.id, 10));
    assert!(flow.report_progress(second.id, 20));
    let binary = PathBuf::from("/engines/second");
    let step = flow.finish_download(
        first.id,
        Ok(DownloadedEngine::new(PathBuf::from("/engines/first"), 1)),
    );
    assert!(matches!(
        step,
        Some(DownloadStep::Discard(downloaded))
            if downloaded.binary.as_path() == std::path::Path::new("/engines/first")
    ));
    assert!(
        flow.finish_download(first.id, Err(EngineError::Storage))
            .is_none()
    );
    let step = flow
        .finish_download(second.id, Ok(DownloadedEngine::new(binary.clone(), 2)))
        .expect("second finishes");
    assert!(matches!(step, DownloadStep::Probe { job, .. } if job.id == second.id));
    assert!(
        flow.finish_probe(first.id, Ok(description("Stale")))
            .is_none()
    );
    let outcome = flow
        .finish_probe(second.id, Ok(description("Current")))
        .expect("current probe");
    assert!(outcome.result.is_ok());
    assert_eq!(flow.engines().entries().len(), 1);
    let blocked = flow.cancel_for_permission();
    assert!(blocked.is_none());
}

#[test]
fn finished_engine_saves_retry_only_when_a_newer_value_was_waiting() {
    let mut flow = InstallEngineFlow::new(InstalledEngines::default());
    flow.request_save().expect("first");
    flow.engines_mut()
        .add(EngineBinary::new("/engines/a"), "A")
        .expect("add");
    assert!(flow.request_save().is_none());
    let next = flow.save_finished(false);
    assert!(matches!(next, Next::Write(write) if write.value().entries().len() == 1));
    assert!(
        matches!(flow.save_finished(false), Next::Failed(engines) if engines.entries().len() == 1)
    );
    let kept = flow.retry_save().expect("kept value retried");
    assert_eq!(kept.value().entries().len(), 1);
    assert!(matches!(flow.save_finished(true), Next::Done));
    assert!(flow.save_settled());
}

#[test]
fn catalogue_installs_store_their_managed_folder_and_user_choices_do_not() {
    let mut flow = loaded_flow(vec![entry("Engine", "top/engine")]);
    let job = flow.start_download(true, 0).expect("start");
    let folder = PathBuf::from("/engines/Engine-1");
    let binary = folder.join("engine");
    flow.finish_download(
        job.id,
        Ok(DownloadedEngine::with_cleanup(
            binary.clone(),
            5,
            folder.clone(),
            true,
        )),
    );
    let outcome = flow
        .finish_probe(job.id, Ok(description("Managed")))
        .expect("probe");
    let managed = outcome.result.expect("installed");
    assert_eq!(managed.managed_folder(), Some(folder.as_path()));
    flow.engines_mut()
        .add(EngineBinary::new("/chosen/engine"), "Chosen")
        .expect("user engine");
    assert_eq!(flow.engines().entries()[1].managed_folder(), None);
    assert!(flow.engines_mut().remove(managed.id()));
    assert_eq!(flow.engines().entries().len(), 1);
    assert_eq!(flow.engines().entries()[0].managed_folder(), None);
}
