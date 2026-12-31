//! Ports and runtime handles the workspace needs from the desktop layer.

mod choose_paths;
mod connect_servers;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::browse_databases::DatabaseCatalogPort;
use kingfisher_app::browse_files::{BrowseError, FileShelf};
use kingfisher_app::clean_database::CleanDatabasePort;
use kingfisher_app::create_database::CreateDatabasePort;
use kingfisher_app::explore_position::ExplorePositionPort;
use kingfisher_app::export_games::{ExportGamesPort, ExportTargetPort};
use kingfisher_app::find_games::FindGamesPort;
use kingfisher_app::import_games::ImportGamesPort;
use kingfisher_app::import_puzzles::{
    ImportPuzzlesError, ImportPuzzlesFlow, ImportPuzzlesPort, ImportRequest, ImportUpdate,
    PuzzleListPort,
};
use kingfisher_app::insert_game::InsertGamePort;
use kingfisher_app::install_engine::{
    DownloadedEngine, EngineEntry, EngineError as CatalogueError, EngineTarget,
};
use kingfisher_app::solve_puzzles::{PuzzleDatabasePort, PuzzleSessionPort};
use kingfisher_app::summarize_player::SummarizePlayerPort;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::future::BoxFuture;
use kingfisher_app::analyse_position::{
    AnalyseError, Analysis, AnalysisSnapshot, EngineConfig, PositionPath,
};
use kingfisher_app::open_game::{GameFileReader, Launch};
use kingfisher_app::play_engine::{GameSetup, PlayError, PlayGame, PlayTab, StartedGame};
use kingfisher_app::play_sound::port::SoundPlayer;
use kingfisher_app::practice_openings::{PracticeStore, PracticeTime};
use kingfisher_app::remember_choice::ChoiceStore;
use kingfisher_app::restore_session::SessionFilePort;
use kingfisher_app::review_game::GameReview;
use kingfisher_app::run_engine::{
    EngineBinary, EngineDescription, EngineError, EngineId, EngineLogEntry,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::save_game::{SaveFilePort, SaveService};
use kingfisher_app::save_image::SaveImagePort;

pub use self::choose_paths::{NewPathPrompt, PromptError, PromptPaths};
pub use self::connect_servers::{AccountPorts, OnlinePorts, UpdatePorts};

/// Runs blocking jobs off the UI thread.
pub trait SpawnJobs: Send + Sync {
    /// Runs `work` on the job runtime and drops its handle when the work finishes.
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>);
}

/// The visible control surface of one tab's live analysis.
pub trait AnalysisControl {
    /// The current analysis snapshot.
    fn snapshot(&self) -> AnalysisSnapshot;
    /// The configured engines.
    fn configurations(&self) -> Vec<EngineConfig>;
    /// Tells the analysis to follow a new position.
    fn navigate(&self, position: PositionPath);
    /// Turns one engine on or off.
    fn set_engine_enabled(&self, engine: &EngineId, enabled: bool) -> Result<(), AnalyseError>;
    /// The last lines exchanged with an engine.
    fn engine_log(&self, engine: &EngineId) -> Vec<EngineLogEntry>;
    /// Resolves when the visible state changes.
    fn changed(&self) -> BoxFuture<'_, ()>;
    /// Stops every engine process and resolves when all have exited.
    fn shutdown(&self) -> BoxFuture<'static, ()>;
}

impl AnalysisControl for Analysis {
    fn snapshot(&self) -> AnalysisSnapshot {
        Analysis::snapshot(self)
    }

    fn configurations(&self) -> Vec<EngineConfig> {
        Analysis::configurations(self)
    }

    fn navigate(&self, position: PositionPath) {
        Analysis::navigate(self, position);
    }

    fn set_engine_enabled(&self, engine: &EngineId, enabled: bool) -> Result<(), AnalyseError> {
        Analysis::set_engine_enabled(self, engine, enabled)
    }

    fn engine_log(&self, engine: &EngineId) -> Vec<EngineLogEntry> {
        Analysis::engine_log(self, engine)
    }

    fn changed(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move { Analysis::changed(self).await })
    }

    fn shutdown(&self) -> BoxFuture<'static, ()> {
        Analysis::shutdown(self)
    }
}

/// Creates live analyses with the runtime the desktop layer owns.
pub trait StartAnalysis: Send + Sync {
    /// Starts analysis for a position with the chosen engines.
    fn start(
        &self,
        position: PositionPath,
        engines: Vec<EngineConfig>,
    ) -> Result<Box<dyn AnalysisControl>, AnalyseError>;
}

/// Checks that a selected file is a UCI engine and reports its name.
pub trait ProbeEngine: Send + Sync {
    /// Runs the UCI handshake and returns the name from `id name`.
    fn probe(&self, binary: &EngineBinary, cancel: Cancel) -> Result<String, EngineError>;

    /// Runs the UCI handshake and returns the full description with options.
    fn describe(
        &self,
        binary: &EngineBinary,
        cancel: Cancel,
    ) -> Result<EngineDescription, EngineError> {
        let name = self.probe(binary, cancel)?;
        Ok(EngineDescription {
            name,
            ..EngineDescription::default()
        })
    }

    /// Presses one button option on a short-lived engine session.
    fn press_option(
        &self,
        binary: &EngineBinary,
        option: &str,
        cancel: Cancel,
    ) -> Result<(), EngineError> {
        let _ = (binary, option, cancel);
        Ok(())
    }
}

/// Lists the engine catalogue and downloads archives through the catalogue port.
pub trait DownloadEngines: Send + Sync {
    /// Fetches the catalogue entries for `target`.
    fn list_catalogue(
        &self,
        target: &EngineTarget,
        cancel: Cancel,
    ) -> Result<Vec<EngineEntry>, CatalogueError>;

    /// Downloads and unpacks one entry, reporting received bytes through `progress`.
    fn download_engine(
        &self,
        entry: &EngineEntry,
        progress: Arc<dyn Fn(u64) + Send + Sync>,
        cancel: Cancel,
    ) -> Result<DownloadedEngine, CatalogueError>;

    /// Removes an installed engine after a failed probe or a discarded download.
    fn discard_download(&self, download: &DownloadedEngine) -> Result<(), CatalogueError>;

    /// Moves a Kingfisher-installed engine folder to the system trash.
    fn trash_engine_folder(&self, folder: &Path) -> Result<(), CatalogueError>;
}

/// Opens another root folder for the Files page.
pub trait OpenFileShelf: Send + Sync {
    /// Creates a shelf rooted at `root`.
    fn open(&self, root: &Path) -> Result<Arc<dyn FileShelf>, BrowseError>;
}

/// A problem found while preparing stored files before the window opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupProblem {
    /// The choice store could not be opened.
    ChoiceStoreUnavailable,
    /// An unreadable choice file was moved aside to this backup.
    ChoiceFileMoved(PathBuf),
    /// A newer choice file format stays untouched and is used from memory.
    ChoiceNewerFormat(u64),
    /// The profile folder could not be created.
    DataFolderUnavailable(PathBuf),
    /// A remembered Files folder disappeared or cannot be read.
    ChosenFolderUnavailable(PathBuf),
}

/// Ports used by opening, editing, saving and restoring games.
pub struct GamePorts {
    /// Reads PGN files.
    pub reader: Arc<dyn GameFileReader>,
    /// Writes PGN saves.
    pub save_port: Arc<dyn SaveFilePort>,
    /// Restores and writes the session file.
    pub session_port: Arc<dyn SessionFilePort>,
    /// Shared per-file save queue.
    pub save_service: Arc<SaveService>,
    /// Saves pictures of the board.
    pub images: Arc<dyn SaveImagePort>,
    /// Shows file dialogs.
    pub prompts: Arc<dyn PromptPaths>,
    /// Profile folder used as dialog starting point.
    pub data_dir: PathBuf,
}

/// Ports used by live engine analysis.
pub struct AnalysisPorts {
    /// Starts live engine analysis.
    pub start: Arc<dyn StartAnalysis>,
}

/// Ports used by whole-game reviews.
pub struct ReviewPorts {
    /// Creates an idle review that runs on the desktop runtime.
    pub create: Arc<dyn Fn() -> GameReview + Send + Sync>,
}

/// One request to start a play game on the runtime the desktop layer owns.
pub struct PlayRequest {
    /// Validated setup of the new game.
    pub setup: GameSetup,
    /// Cancellation for the start job.
    pub cancel: Cancel,
}

/// Starts, closes and drains play games without exposing Tokio to the UI.
pub trait PlayRuntime: Send + Sync {
    /// Starts a game and returns its background event stream.
    fn start(&self, request: PlayRequest) -> BoxFuture<'static, Result<StartedGame, PlayError>>;

    /// Stops the start job and engine processes of a play tab.
    fn close(&self, tab: PlayTab) -> BoxFuture<'static, ()>;

    /// Stops the engine processes of a started game.
    fn close_game(&self, game: PlayGame) -> BoxFuture<'static, ()>;
}

/// Ports used by the play engine activity.
pub struct PlayPorts {
    /// Runs play games on the desktop runtime.
    pub runtime: Arc<dyn PlayRuntime>,
    /// Returns today's date for PGN tags as `YYYY.MM.DD`.
    pub today: Arc<dyn Fn() -> String + Send + Sync>,
}

/// Ports used by the opening practice activity.
pub struct PracticePorts {
    /// Reads repertoires and keeps their progress.
    pub store: Arc<dyn PracticeStore>,
    /// The time of day that decides which cards are due.
    pub now: Arc<dyn Fn() -> PracticeTime + Send + Sync>,
}

/// A stream of updates from one running puzzle import job.
pub trait ImportUpdates: Send {
    /// Waits for the next update, or returns `None` when the job ended.
    fn next(&mut self) -> BoxFuture<'_, Option<ImportUpdate>>;
}

/// Starts puzzle imports on the runtime the desktop layer owns.
pub trait PuzzleRuntime: Send + Sync {
    /// Starts the import job announced by an effect and returns its updates.
    ///
    /// # Errors
    ///
    /// Returns an error when the job number is stale or the request is invalid.
    fn begin_import(
        &self,
        flow: &mut ImportPuzzlesFlow,
        job: u64,
        request: ImportRequest,
    ) -> Result<Box<dyn ImportUpdates>, ImportPuzzlesError>;
}

/// Ports used by the puzzle solving and import activity.
pub struct PuzzlePorts {
    /// Opens and deletes puzzle databases.
    pub databases: Arc<dyn PuzzleDatabasePort>,
    /// Reads and writes one session file per database.
    pub sessions: Arc<dyn PuzzleSessionPort>,
    /// Imports puzzle CSV lists into new databases.
    pub importer: Arc<dyn ImportPuzzlesPort>,
    /// Downloads the puzzle list of Lichess.
    pub lists: Arc<dyn PuzzleListPort>,
    /// Runs puzzle imports on the desktop runtime.
    pub runtime: Arc<dyn PuzzleRuntime>,
}

/// Ports used by the Engines page and catalogue downloads.
pub struct EnginePorts {
    /// Checks candidate engine binaries and reports their options.
    pub probe: Arc<dyn ProbeEngine>,
    /// Lists the catalogue and downloads archives.
    pub downloads: Arc<dyn DownloadEngines>,
    /// Shared network permission checked before every request.
    pub permission: Arc<NetworkPermission>,
    /// Platform target sent to the engine catalogue.
    pub target: EngineTarget,
}

/// Ports used by the Files page.
pub struct FilePorts {
    /// Storage of the current shelf root.
    pub shelf: Arc<dyn FileShelf>,
    /// Opens another shelf root when the user chooses a folder.
    pub opener: Arc<dyn OpenFileShelf>,
    /// Display path of the current shelf root.
    pub root: PathBuf,
}

/// Ports used by the databases pages and explorer.
pub struct DatabasePorts {
    /// Lists, inspects, renames and trashes database files.
    pub catalog: Arc<dyn DatabaseCatalogPort>,
    /// Creates empty database files.
    pub create: Arc<dyn CreateDatabasePort>,
    /// Imports PGN sources into a database.
    pub import: Arc<dyn ImportGamesPort>,
    /// Streams database games as PGN.
    pub export: Arc<dyn ExportGamesPort>,
    /// Atomically writes exported PGN files.
    pub export_target: Arc<dyn ExportTargetPort>,
    /// Writes single games.
    pub insert: Arc<dyn InsertGamePort>,
    /// Deletes games and frees space.
    pub clean: Arc<dyn CleanDatabasePort>,
    /// Searches, lists and loads games from databases.
    pub find: Arc<dyn FindGamesPort>,
    /// Reads the games of one player.
    pub players: Arc<dyn SummarizePlayerPort>,
    /// Explores moves after a position in a database.
    pub explore: Arc<dyn ExplorePositionPort>,
    /// Folder that contains the managed database files.
    pub folder: PathBuf,
}

/// Ports and startup data shared by all routes.
pub struct WorkspacePorts {
    /// Stores remembered choices.
    pub choices: Arc<dyn ChoiceStore>,
    /// Runs blocking jobs.
    pub jobs: Arc<dyn SpawnJobs>,
    /// Monotonic elapsed time for debounces.
    pub clock: Arc<dyn Fn() -> Duration + Send + Sync>,
    /// What this start asks for, and then what further starts of the program hand over.
    pub launches: UnboundedReceiver<Launch>,
    /// Problems from opening the profile before the window.
    pub startup_problems: Vec<StartupProblem>,
}

/// Everything the workspace needs from its environment, grouped per flow.
pub struct Services {
    /// Game tabs and session persistence.
    pub game: GamePorts,
    /// Live analysis ports.
    pub analysis: AnalysisPorts,
    /// Engine list and catalogue ports.
    pub engines: EnginePorts,
    /// Whole-game review ports.
    pub reviews: ReviewPorts,
    /// Play engine ports.
    pub play: PlayPorts,
    /// Puzzle solving and import ports.
    pub puzzles: PuzzlePorts,
    /// Opening practice ports.
    pub practice: PracticePorts,
    /// Files page ports.
    pub files: FilePorts,
    /// Database pages and explorer ports.
    pub databases: DatabasePorts,
    /// Accounts page ports.
    pub accounts: AccountPorts,
    /// Release ports.
    pub updates: UpdatePorts,
    /// Online explorer and tablebase ports.
    pub online: OnlinePorts,
    /// Shared workspace runtime and startup data.
    pub workspace: WorkspacePorts,
    /// Plays sounds off the UI thread.
    pub sound: Arc<dyn SoundPlayer>,
}

impl Services {
    /// The current elapsed time.
    pub fn now(&self) -> Duration {
        (self.workspace.clock)()
    }
}
