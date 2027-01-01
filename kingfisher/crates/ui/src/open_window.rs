//! The Kingfisher window, its tabs, file routes and dialogs.

mod analyse_engines;
mod analyse_tab;
mod arrange_window;
mod arrange_workspace;
mod browse_databases;
mod browse_files;
mod change_keys;
mod change_settings;
mod check_update;
mod choose_games;
mod choose_save;
mod clean_database;
mod close_activity;
mod close_window;
mod connect_account;
mod copy_games;
mod create_database;
mod create_game_view;
mod describe_activity;
mod describe_tab;
mod explore_online;
mod explore_position;
mod export_games;
mod find_fide_player;
mod find_games;
mod find_help;
mod import_games;
mod insert_game;
mod install_engine;
mod list_commands;
mod navigate_tabs;
mod navigate_window;
mod open_activity;
mod open_files;
mod open_launch;
mod open_neighbour;
mod paste_game;
mod play_games;
mod practice_openings;
mod press_shortcuts;
mod probe_tablebase;
mod render_workspace;
mod report_problems;
mod request_online;
mod resolve_window;
mod restore_session;
mod review_game;
mod save_auto;
mod save_image;
mod save_into_file;
mod save_ordered;
mod save_tab;
mod set_up_position;
mod show_databases;
mod show_explorer;
mod show_menus;
mod show_overlay;
mod show_page;
mod solve_puzzles;
mod start_environment;
mod start_workspace;
mod summarize_player;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

use crate::browse_files::BrowseFilesView;
use crate::edit_game::GamePanel;
use crate::install_engine::{InstallEngineEvent, InstallEngineState, InstallEngineView};
use crate::report_problem::Problem;
use crate::save_game::DecisionDialogView;
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, Render,
    SharedString, Subscription, Task, TitlebarOptions, Window, WindowHandle, WindowOptions,
    prelude::*, px, size,
};
use kingfisher_app::arrange_tabs::{Page, Pages, TabId, Tabs};
use kingfisher_app::browse_files::FilesSession;
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::find_games::GameId;
use kingfisher_app::install_engine::InstallEngineFlow;
use kingfisher_app::remember_window::WindowPlacement;
use kingfisher_app::restore_session::WriteSession;
use kingfisher_app::save_game::SaveRequest;

use self::arrange_workspace::{ActivePanel, Dialogs, RecentState, SaveState};
use self::change_settings::SettingsState;
pub use self::describe_activity::{
    ActivityFlushError, Closing, ClosingQuestion, EngineListing, TabActivity,
};
use self::save_ordered::OrderedSaves;
pub use self::start_environment::{
    AccountPorts, AnalysisControl, AnalysisPorts, DatabasePorts, DownloadEngines, EnginePorts,
    FilePorts, GamePorts, ImportUpdates, NewPathPrompt, OnlinePorts, OpenFileShelf, PlayPorts,
    PlayRequest, PlayRuntime, PracticePorts, ProbeEngine, PromptError, PromptPaths, PuzzlePorts,
    PuzzleRuntime, ReviewPorts, Services, SpawnJobs, StartAnalysis, StartupProblem, UpdatePorts,
    WorkspacePorts,
};
use crate::arrange_tabs::TabBarView;
use crate::open_game::StartPageView;
use crate::set_up_position::SetupPositionView;

/// Name under which desktops group the windows of the program and find their icon.
pub const APP_ID: &str = "kingfisher";
const WINDOW_TITLE: &str = "Kingfisher";
const DEFAULT_WIDTH: f32 = 1280.0;
const DEFAULT_HEIGHT: f32 = 820.0;
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 480.0;

pub(super) struct SaveQuestion {
    pub(super) tab_id: TabId,
    pub(super) request: SaveRequest,
    pub(super) continuation: SaveContinuation,
    pub(super) error: kingfisher_app::save_game::SaveGameError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SaveContinuation {
    Manual,
    Auto,
    CloseTab,
    QuitSave,
}

pub(super) struct SaveTask {
    pub(super) tab_id: TabId,
    pub(super) request: SaveRequest,
    pub(super) continuation: SaveContinuation,
}

#[derive(Clone, Copy)]
pub(super) struct ActivityClose {
    pub(super) tab_id: TabId,
    pub(super) quit: bool,
}

/// The games the user was asked to delete.
pub(super) struct DeleteGames {
    pub(super) database: PathBuf,
    pub(super) games: Vec<GameId>,
}

pub(super) enum DialogState {
    Save(SaveQuestion),
    Activity(ActivityClose),
    CloseTab(TabId),
    Quit { changed: Vec<TabId> },
    DatabaseRunning,
    CleanDatabase(PathBuf),
    DeleteGames(DeleteGames),
    SessionWriteFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PendingClose {
    Tab(TabId),
    Quit,
}

/// What went wrong before a background job could return its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum JobFailure {
    /// The job panicked.
    Panicked,
    /// The job was dropped without running or sending a result.
    Cancelled,
}

/// The root view of the Kingfisher window.
pub struct Workspace {
    services: Services,
    tabs: Tabs,
    focus_handle: FocusHandle,
    start_page: Entity<StartPageView>,
    tab_bar: Entity<TabBarView>,
    decision_dialog: Entity<DecisionDialogView>,
    browse_view: Entity<BrowseFilesView>,
    databases: show_databases::DatabasePage,
    accounts: connect_account::AccountsPage,
    update: kingfisher_app::check_update::UpdateState,
    install_view: Entity<InstallEngineView>,
    settings: SettingsState,
    pages: Pages,
    files: FilesSession,
    /// Ends the count of the games in one file.
    file_count: Option<kingfisher_app::run_jobs::Cancel>,
    install_flow: InstallEngineFlow,
    overlay: Option<show_overlay::Overlay>,
    dialogs: Dialogs,
    active: ActivePanel,
    activities: HashMap<TabId, Box<dyn TabActivity>>,
    setups: HashMap<TabId, Entity<SetupPositionView>>,
    reviews: review_game::Reviews,
    practice: practice_openings::PracticeShared,
    explorer: show_explorer::Explorers,
    /// Whether the moves of all games are hidden, to guess them.
    moves_hidden: bool,
    /// The side panel each game tab shows.
    panels: HashMap<TabId, GamePanel>,
    activating: HashSet<TabId>,
    saving: SaveState,
    saves: OrderedSaves,
    activity_flushing: bool,
    recent: RecentState,
    init_done: bool,
    session: WriteSession,
    window_handle: Option<AnyWindowHandle>,
    /// Waits for what later starts of the program hand over.
    launches: Task<()>,
    window_placement: Option<WindowPlacement>,
    /// Keeps the window observers alive.
    _subscriptions: Vec<Subscription>,
    problems: VecDeque<Problem>,
    timer_task: Task<()>,
}

impl Workspace {
    fn emit_problem(&mut self, problem: Problem, cx: &mut Context<Self>) {
        self.problems.push_back(problem);
        cx.notify();
    }

    /// Runs a user route after everything typed became part of the game.
    fn run_route<R>(
        &mut self,
        cx: &mut Context<Self>,
        route: impl FnOnce(&mut Self, &mut Context<Self>) -> R,
    ) -> R {
        self.finish_active_comment(cx);
        self.finish_active_tags(cx);
        route(self, cx)
    }

    fn finish_active_comment(&mut self, cx: &mut Context<Self>) {
        let Some((tab_id, view)) = self.active.view.clone() else {
            return;
        };
        let pending = view.update(cx, |view, cx| view.take_pending_comment(cx));
        let Some((node, text)) = pending else {
            return;
        };
        let snapshot = self.apply_game_update(
            tab_id,
            &mut |game| {
                drop(game.apply(kingfisher_domain::edit_tree::Edit::SetComment {
                    node,
                    text: text.clone(),
                }));
            },
            cx,
        );
        if snapshot.is_some() {
            view.update(cx, |view, cx| view.reload(cx));
            self.focus_active(cx);
        }
    }

    fn finish_active_tags(&mut self, cx: &mut Context<Self>) {
        let Some((tab_id, view)) = self.active.view.clone() else {
            return;
        };
        let edits = view.update(cx, |view, cx| view.take_pending_tags(cx));
        if edits.is_empty() {
            return;
        }
        let mut change = |game: &mut EditedGame| drop(game.apply_all(edits.clone()));
        if self.apply_game_update(tab_id, &mut change, cx).is_some() {
            view.update(cx, |view, cx| view.reload(cx));
        }
    }

    fn dismiss_problem(&mut self, cx: &mut Context<Self>) {
        self.problems.pop_front();
        cx.notify();
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_workspace(window, cx)
    }
}

/// The reason the Kingfisher window could not be opened.
#[derive(Debug, thiserror::Error)]
#[error("could not open the Kingfisher window: {source}")]
pub struct OpenWindowError {
    source: Box<dyn std::error::Error + Send + Sync>,
}

/// Opens the Kingfisher window with its title, initial size and minimum size.
///
/// # Errors
///
/// Returns [`OpenWindowError`] when GPUI cannot create the window.
pub async fn open_window(
    cx: &gpui::AsyncApp,
    services: Services,
) -> Result<WindowHandle<Workspace>, OpenWindowError> {
    let remembered = kingfisher_app::remember_window::load(services.workspace.choices.as_ref()).0;
    let (bounds, maximized) = cx.update(|cx| {
        let fallback = Bounds::centered(None, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)), cx);
        let screens = resolve_window::screens(cx);
        resolve_window::resolve(remembered, &screens, fallback)
    });
    let mut options = WindowOptions {
        app_id: Some(APP_ID.to_owned()),
        window_bounds: Some(resolve_window::window_bounds(bounds, maximized)),
        ..Default::default()
    };
    options.window_min_size = Some(size(px(MIN_WIDTH), px(MIN_HEIGHT)));
    options.titlebar = Some(TitlebarOptions {
        title: Some(SharedString::from(WINDOW_TITLE)),
        ..Default::default()
    });
    let opening = cx.open_window(options, |window, cx| {
        let workspace = cx.new(|cx| Workspace::new(cx, services));
        let window_handle = window.window_handle();
        workspace.update(cx, |workspace, cx| {
            workspace.window_handle = Some(window_handle);
            workspace.attach_window(window, cx);
        });
        let focus = workspace.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let weak = workspace.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |workspace, cx| workspace.request_quit(window, cx))
                .unwrap_or(true)
        });
        workspace
    });
    opening.await.map_err(open_window_error)
}

fn open_window_error<E>(error: E) -> OpenWindowError
where
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    OpenWindowError {
        source: error.into(),
    }
}
