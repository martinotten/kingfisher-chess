//! Builds the adapters and services passed to the workspace.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use kingfisher_app::remember_choice::{ChoiceStore, MemoryStore};
use kingfisher_app::save_game::SaveService;
use kingfisher_engine::run_engine::UciEngineLauncher;
use kingfisher_files::create_profile_dir::create_profile_dir;
use kingfisher_files::open_game::FileGameReader;
use kingfisher_files::remember_choice::{self, StoreNotice};
use kingfisher_files::restore_session::FileSessionPort;
use kingfisher_files::save_game::FileSavePort;
use kingfisher_ui::open_window::{Launch, Services, StartupProblem};
use tokio::runtime::Handle;

use crate::choose_paths::GpuiPrompts;
use crate::spawn_jobs::BlockingJobs;
use crate::start_analysis::{LocalAnalysis, LocalEngineProbe};

/// Creates services with the real adapters for `data_dir`.
pub fn build_services(data_dir: PathBuf, launch: Launch, runtime: Handle) -> Services {
    let mut problems = Vec::new();
    if create_profile_dir(&data_dir).is_err() {
        problems.push(StartupProblem::DataFolderUnavailable(data_dir.clone()));
    }
    let choices = open_choices(&data_dir, &mut problems);
    let start = Instant::now();
    Services {
        reader: Arc::new(FileGameReader),
        save_port: Arc::new(FileSavePort),
        session_port: Arc::new(FileSessionPort::new(&data_dir)),
        choices,
        jobs: Arc::new(BlockingJobs::new(runtime.clone())),
        prompts: Arc::new(GpuiPrompts),
        analysis: Arc::new(LocalAnalysis::new(
            runtime.clone(),
            Arc::new(UciEngineLauncher::new()),
        )),
        engine_probe: Arc::new(LocalEngineProbe::new(
            runtime,
            Arc::new(UciEngineLauncher::new()),
        )),
        clock: Arc::new(move || start.elapsed()),
        save_service: Arc::new(SaveService::new()),
        data_dir,
        launch,
        startup_problems: problems,
    }
}

fn open_choices(data_dir: &Path, problems: &mut Vec<StartupProblem>) -> Arc<dyn ChoiceStore> {
    match remember_choice::open(data_dir) {
        Ok((store, notice)) => {
            if let Some(notice) = notice {
                problems.push(match notice {
                    StoreNotice::UnreadableFile { backup } => {
                        StartupProblem::ChoiceFileMoved(backup)
                    }
                    StoreNotice::NewerFormat { format } => {
                        StartupProblem::ChoiceNewerFormat(format)
                    }
                });
            }
            Arc::new(store)
        }
        Err(_) => {
            problems.push(StartupProblem::ChoiceStoreUnavailable);
            Arc::new(MemoryStore::new())
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::disallowed_methods,
        reason = "tests seed profile files to test the real file adapter fallback"
    )]

    use super::*;
    use crate::start_runtime::{start_runtime, stop_runtime};
    use tempfile::tempdir;

    #[test]
    fn broken_profile_folder_falls_back_to_memory_and_reports_it() {
        let dir = tempdir().expect("temp");
        let profile = dir.path().join("profile-file");
        std::fs::write(&profile, "not a folder").expect("blocker");
        let runtime = start_runtime().expect("runtime");
        let services = build_services(profile, Launch::default(), runtime.handle().clone());
        assert!(
            services
                .startup_problems
                .iter()
                .any(|item| matches!(item, StartupProblem::DataFolderUnavailable(_)))
        );
        assert!(
            services
                .startup_problems
                .iter()
                .any(|item| matches!(item, StartupProblem::ChoiceStoreUnavailable))
        );
        assert!(services.choices.read("any.key").is_none());
        assert!((services.clock)().as_secs() < 60);
        stop_runtime(runtime);
    }

    #[test]
    fn unreadable_choice_file_is_reported_as_moved_aside() {
        let dir = tempdir().expect("temp");
        std::fs::write(dir.path().join("choices.json"), "broken").expect("seed");
        let runtime = start_runtime().expect("runtime");
        let services = build_services(
            dir.path().to_path_buf(),
            Launch::default(),
            runtime.handle().clone(),
        );
        assert!(
            services
                .startup_problems
                .iter()
                .any(|item| matches!(item, StartupProblem::ChoiceFileMoved(_)))
        );
        assert!(dir.path().join("choices.json.unreadable-1").exists());
        stop_runtime(runtime);
    }

    #[test]
    fn newer_choice_format_is_reported_and_left_untouched() {
        let dir = tempdir().expect("temp");
        let original = r#"{"format":9,"choices":{}}"#;
        std::fs::write(dir.path().join("choices.json"), original).expect("seed");
        let runtime = start_runtime().expect("runtime");
        let services = build_services(
            dir.path().to_path_buf(),
            Launch::default(),
            runtime.handle().clone(),
        );
        assert!(
            services
                .startup_problems
                .iter()
                .any(|item| matches!(item, StartupProblem::ChoiceNewerFormat(9)))
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("choices.json")).expect("still there"),
            original
        );
        stop_runtime(runtime);
    }
}
