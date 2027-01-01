//! Builds the adapters and services passed to the workspace.

mod build_fallbacks;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use futures_channel::mpsc::UnboundedReceiver;
use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::browse_files::{self, FileShelf};
use kingfisher_app::check_update::{Repository, UpdateChecker, UpdateHttp};
use kingfisher_app::connect_account::AccountFlow;
use kingfisher_app::explore_online::{Explorer, ExplorerHttp};
use kingfisher_app::find_fide_player::{FideHttp, FideList};
use kingfisher_app::import_puzzles::PuzzleListPort;
use kingfisher_app::install_engine::{EngineCatalogue, EngineTarget};
use kingfisher_app::open_game::Launch;
use kingfisher_app::paste_game::{GameFetcher, LinkHttp};
use kingfisher_app::play_engine::format_date;
use kingfisher_app::practice_openings::{PracticeTime, Timestamp, UtcOffset};
use kingfisher_app::probe_tablebase::{Tablebase, TablebaseHttp};
use kingfisher_app::remember_choice::{ChoiceStore, MemoryStore};
use kingfisher_app::review_game::GameReview;
use kingfisher_app::run_engine::EngineLauncher;
use kingfisher_app::save_game::SaveService;
use kingfisher_duckdb::browse_databases::DuckDbCatalog;
use kingfisher_duckdb::clean_database::DuckDbCleaner;
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::explore_position::DuckDbExplorer;
use kingfisher_duckdb::export_games::DuckDbExporter;
use kingfisher_duckdb::find_games::DuckDbFinder;
use kingfisher_duckdb::import_games::DuckDbImporter;
use kingfisher_duckdb::import_puzzles::DuckDbPuzzleImporter;
use kingfisher_duckdb::insert_game::DuckDbInserter;
use kingfisher_duckdb::solve_puzzles::DuckDbPuzzleDatabase;
use kingfisher_duckdb::summarize_player::DuckDbPlayers;
use kingfisher_engine::run_engine::{EngineTimeouts, UciEngineLauncher};
use kingfisher_files::browse_files::DiskShelf;
use kingfisher_files::connect_account::InboxFolder;
use kingfisher_files::create_profile_dir::create_profile_dir;
use kingfisher_files::export_games::FileExportTarget;
use kingfisher_files::open_game::FileGameReader;
use kingfisher_files::play_engine::FileOpeningBook;
use kingfisher_files::practice_openings::FilePracticeStore;
use kingfisher_files::remember_choice::{self, StoreNotice};
use kingfisher_files::restore_session::FileSessionPort;
use kingfisher_files::save_game::FileSavePort;
use kingfisher_files::save_image::ImageFiles;
use kingfisher_files::solve_puzzles::PuzzleSessionFiles;
use kingfisher_sound::play_sound::SoundOutput;
use kingfisher_ui::open_window::{
    AccountPorts, AnalysisPorts, DatabasePorts, EnginePorts, FilePorts, GamePorts, OnlinePorts,
    PlayPorts, PracticePorts, PuzzlePorts, ReviewPorts, Services, StartupProblem, UpdatePorts,
    WorkspacePorts,
};
use tokio::runtime::Handle;

use self::build_fallbacks::{DiskShelves, UnavailableShelf};
use crate::choose_paths::GpuiPrompts;
use crate::connect_servers::Servers;
use crate::spawn_jobs::BlockingJobs;
use crate::start_analysis::{LocalAnalysis, LocalDownloads, LocalEngineProbe};
use crate::start_games::LocalPlay;
use crate::start_puzzles::LocalPuzzleRuntime;

/// Creates services with the real adapters for `data_dir`.
pub fn build_services(
    data_dir: PathBuf,
    launches: UnboundedReceiver<Launch>,
    runtime: Handle,
) -> Services {
    build_services_with(data_dir, launches, runtime, Servers::connect)
}

/// Creates services that reach the servers through what `connect` returns.
pub fn build_services_with(
    data_dir: PathBuf,
    launches: UnboundedReceiver<Launch>,
    runtime: Handle,
    connect: impl FnOnce(&NetworkPermission, &Handle) -> Servers,
) -> Services {
    let mut problems = Vec::new();
    if create_profile_dir(&data_dir).is_err() {
        problems.push(StartupProblem::DataFolderUnavailable(data_dir.clone()));
    }
    let databases = database_ports(data_dir.join("databases"), &mut problems);
    let choices = open_choices(&data_dir, &mut problems);
    let (permission, _) = NetworkPermission::load(choices.as_ref());
    let permission = Arc::new(permission);
    let launcher: Arc<dyn EngineLauncher> =
        Arc::new(UciEngineLauncher::new(EngineTimeouts::default()));
    let start = Instant::now();
    let default_root = data_dir.join("games");
    let (file_root, shelf) = open_files_root(&default_root, choices.as_ref(), &mut problems);
    let servers = connect(&permission, &runtime);
    let catalogue = EngineCatalogue::new(servers.engines);
    let downloads = LocalDownloads::new(runtime.clone(), catalogue, data_dir.join("engines"));
    Services {
        puzzles: puzzle_ports(&runtime, &data_dir, servers.puzzles),
        practice: practice_ports(&data_dir),
        accounts: account_ports(servers.accounts, &data_dir),
        game: game_ports(data_dir),
        analysis: AnalysisPorts {
            start: Arc::new(LocalAnalysis::new(runtime.clone(), launcher.clone())),
        },
        engines: engine_ports(&runtime, &launcher, downloads, permission),
        reviews: review_ports(&runtime, &launcher),
        play: play_ports(&runtime, launcher),
        files: FilePorts {
            shelf,
            opener: Arc::new(DiskShelves),
            root: file_root,
        },
        databases,
        updates: update_ports(servers.releases),
        online: online_ports(
            servers.explorer,
            servers.tablebase,
            servers.fide,
            servers.games,
        ),
        workspace: WorkspacePorts {
            choices,
            jobs: Arc::new(BlockingJobs::new(runtime)),
            clock: Arc::new(move || start.elapsed()),
            launches,
            startup_problems: problems,
        },
        sound: Arc::new(SoundOutput::new()),
    }
}

fn account_ports(flow: AccountFlow, data_dir: &Path) -> AccountPorts {
    AccountPorts {
        flow: Arc::new(flow),
        inbox: Arc::new(InboxFolder::new(data_dir.join("inbox"))),
    }
}

fn engine_ports(
    runtime: &Handle,
    launcher: &Arc<dyn EngineLauncher>,
    downloads: LocalDownloads,
    permission: Arc<NetworkPermission>,
) -> EnginePorts {
    EnginePorts {
        probe: Arc::new(LocalEngineProbe::new(runtime.clone(), Arc::clone(launcher))),
        downloads: Arc::new(downloads),
        permission,
        target: EngineTarget::current(),
    }
}

fn update_ports(releases: Arc<dyn UpdateHttp>) -> UpdatePorts {
    UpdatePorts {
        checker: Arc::new(UpdateChecker::new(releases, Repository::kingfisher())),
        current: env!("CARGO_PKG_VERSION"),
    }
}

fn online_ports(
    explorer: Arc<dyn ExplorerHttp>,
    tablebase: Arc<dyn TablebaseHttp>,
    fide: Arc<dyn FideHttp>,
    games: Arc<dyn LinkHttp>,
) -> OnlinePorts {
    OnlinePorts {
        explorer: Arc::new(Explorer::new(explorer)),
        tablebase: Arc::new(Tablebase::new(tablebase)),
        fide: Arc::new(FideList::new(fide)),
        games: Arc::new(GameFetcher::new(games)),
    }
}

fn game_ports(data_dir: PathBuf) -> GamePorts {
    GamePorts {
        reader: Arc::new(FileGameReader),
        save_port: Arc::new(FileSavePort),
        session_port: Arc::new(FileSessionPort::new(&data_dir)),
        save_service: Arc::new(SaveService::new()),
        images: Arc::new(ImageFiles),
        prompts: Arc::new(GpuiPrompts),
        data_dir,
    }
}

fn review_ports(runtime: &Handle, launcher: &Arc<dyn EngineLauncher>) -> ReviewPorts {
    let (runtime, launcher) = (runtime.clone(), Arc::clone(launcher));
    ReviewPorts {
        create: Arc::new(move || GameReview::new(Arc::clone(&launcher), &runtime)),
    }
}

fn puzzle_ports(runtime: &Handle, data_dir: &Path, lists: Arc<dyn PuzzleListPort>) -> PuzzlePorts {
    PuzzlePorts {
        databases: Arc::new(DuckDbPuzzleDatabase::new()),
        sessions: Arc::new(PuzzleSessionFiles::new(data_dir)),
        importer: Arc::new(DuckDbPuzzleImporter::new()),
        lists,
        runtime: Arc::new(LocalPuzzleRuntime::new(runtime.clone())),
    }
}

fn practice_ports(data_dir: &Path) -> PracticePorts {
    PracticePorts {
        store: Arc::new(FilePracticeStore::new(data_dir)),
        now: Arc::new(local_time),
    }
}

/// The time and the distance to UTC that cuts days at local midnight.
fn local_time() -> PracticeTime {
    let now = jiff::Zoned::now();
    let offset = UtcOffset::from_minutes(now.offset().seconds() / 60);
    PracticeTime::new(
        Timestamp(now.timestamp().as_millisecond()),
        offset.unwrap_or_else(UtcOffset::utc),
    )
}

fn local_today() -> String {
    format_date(jiff::Zoned::now().date())
}

fn play_ports(runtime: &Handle, launcher: Arc<dyn EngineLauncher>) -> PlayPorts {
    PlayPorts {
        runtime: Arc::new(LocalPlay::new(
            runtime.clone(),
            launcher,
            Arc::new(FileOpeningBook),
        )),
        today: Arc::new(local_today),
    }
}

fn database_ports(folder: PathBuf, problems: &mut Vec<StartupProblem>) -> DatabasePorts {
    if create_profile_dir(&folder).is_err() {
        problems.push(StartupProblem::DataFolderUnavailable(folder.clone()));
    }
    DatabasePorts {
        catalog: Arc::new(DuckDbCatalog::new()),
        create: Arc::new(DuckDbCreator::new()),
        import: Arc::new(DuckDbImporter::new()),
        export: Arc::new(DuckDbExporter::new()),
        export_target: Arc::new(FileExportTarget::new()),
        insert: Arc::new(DuckDbInserter),
        clean: Arc::new(DuckDbCleaner),
        find: Arc::new(DuckDbFinder::new()),
        players: Arc::new(DuckDbPlayers),
        explore: Arc::new(DuckDbExplorer::new()),
        folder,
    }
}

fn open_files_root(
    default_root: &Path,
    choices: &dyn ChoiceStore,
    problems: &mut Vec<StartupProblem>,
) -> (PathBuf, Arc<dyn FileShelf>) {
    let (remembered, _) = browse_files::load_root(choices);
    if let Some(root) = remembered {
        if root.is_dir()
            && std::fs::read_dir(&root).is_ok()
            && let Ok(shelf) = DiskShelf::new(&root)
        {
            return (root, Arc::new(shelf));
        }
        problems.push(StartupProblem::ChosenFolderUnavailable(root));
    }
    let shelf: Arc<dyn FileShelf> = match DiskShelf::new(default_root) {
        Ok(shelf) => Arc::new(shelf),
        Err(_) => Arc::new(UnavailableShelf),
    };
    (default_root.to_path_buf(), shelf)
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
    use crate::forward_launch::queue_launch;
    use crate::start_runtime::{start_runtime, stop_runtime};
    use tempfile::tempdir;

    #[test]
    fn broken_profile_folder_falls_back_to_memory_and_reports_it() {
        let dir = tempdir().expect("temp");
        let profile = dir.path().join("profile-file");
        std::fs::write(&profile, "not a folder").expect("blocker");
        let runtime = start_runtime().expect("runtime");
        let services = build_services(
            profile,
            queue_launch(Launch::default()).1,
            runtime.handle().clone(),
        );
        assert!(
            services
                .workspace
                .startup_problems
                .iter()
                .any(|item| matches!(item, StartupProblem::DataFolderUnavailable(_)))
        );
        assert!(
            services
                .workspace
                .startup_problems
                .iter()
                .any(|item| matches!(item, StartupProblem::ChoiceStoreUnavailable))
        );
        assert!(services.workspace.choices.read("any.key").is_none());
        assert!((services.workspace.clock)().as_secs() < 60);
        stop_runtime(runtime);
    }

    #[test]
    fn unreadable_choice_file_is_reported_as_moved_aside() {
        let dir = tempdir().expect("temp");
        std::fs::write(dir.path().join("choices.json"), "broken").expect("seed");
        let runtime = start_runtime().expect("runtime");
        let services = build_services(
            dir.path().to_path_buf(),
            queue_launch(Launch::default()).1,
            runtime.handle().clone(),
        );
        assert!(
            services
                .workspace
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
            queue_launch(Launch::default()).1,
            runtime.handle().clone(),
        );
        assert!(
            services
                .workspace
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

    #[test]
    fn remembered_files_folder_is_used_after_a_restart() {
        let dir = tempdir().expect("temp");
        let chosen = dir.path().join("library");
        std::fs::create_dir_all(&chosen).expect("chosen");
        {
            let (store, _) = kingfisher_files::remember_choice::open(dir.path()).expect("store");
            browse_files::save_root(&store, &chosen).expect("remember");
        }
        let runtime = start_runtime().expect("runtime");
        let services = build_services(
            dir.path().to_path_buf(),
            queue_launch(Launch::default()).1,
            runtime.handle().clone(),
        );
        assert_eq!(services.files.root, chosen);
        assert!(services.files.shelf.list().is_ok());
        stop_runtime(runtime);
    }

    #[test]
    fn missing_remembered_folder_is_reported_falls_back_and_stays_remembered() {
        let dir = tempdir().expect("temp");
        let gone = dir.path().join("unplugged");
        {
            let (store, _) = kingfisher_files::remember_choice::open(dir.path()).expect("store");
            browse_files::save_root(&store, &gone).expect("remember");
        }
        let runtime = start_runtime().expect("runtime");
        let services = build_services(
            dir.path().to_path_buf(),
            queue_launch(Launch::default()).1,
            runtime.handle().clone(),
        );
        assert_eq!(services.files.root, dir.path().join("games"));
        assert!(services.workspace.startup_problems.iter().any(
            |problem| matches!(problem, StartupProblem::ChosenFolderUnavailable(path) if path == &gone)
        ));
        let (kept, _) = browse_files::load_root(services.workspace.choices.as_ref());
        assert_eq!(kept, Some(gone));
        stop_runtime(runtime);
    }
}
