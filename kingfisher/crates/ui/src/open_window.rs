//! The Kingfisher window, its tabs, file routes and dialogs.

mod analyse_tab;
mod arrange_window;
mod choose_save;
mod close_window;
mod navigate_window;
mod open_files;
mod press_shortcuts;
mod render_workspace;
mod report_problems;
mod restore_session;
mod save_auto;
mod save_tab;
mod start_environment;
mod start_workspace;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

use crate::report_problem::Problem;
use crate::save_game::DecisionDialogView;
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, Render,
    SharedString, Task, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions,
    prelude::*, px, size,
};
use kingfisher_app::arrange_tabs::{TabId, Tabs};
use kingfisher_app::locate_game::OpenedFile;
use kingfisher_app::open_game::{RecentEntry, RecentFiles};
use kingfisher_app::restore_session::WriteSession;
use kingfisher_app::run_engine::EngineBinary;
use kingfisher_app::save_game::{AutoSave, AutoSaveSetting, SaveRequest};

use self::analyse_tab::ActiveAnalysis;
pub use self::start_environment::{
    AnalysisControl, Launch, NewPathPrompt, PromptError, PromptPaths, Services, SpawnJobs,
    StartAnalysis, StartupProblem,
};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::arrange_tabs::TabBarView;
use crate::edit_game::EditGameView;
use crate::open_game::{GameChooserView, StartPageView};

const WINDOW_TITLE: &str = "Kingfisher";
const DEFAULT_WIDTH: f32 = 960.0;
const DEFAULT_HEIGHT: f32 = 640.0;
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 480.0;
const TICK_MS: u64 = 50;

/// One row of the game chooser with where it lives in its opened file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ChooserTarget {
    pub(super) file: usize,
    pub(super) game: usize,
}

pub(super) struct ChooserState {
    pub(super) files: Vec<OpenedFile>,
    pub(super) targets: Vec<ChooserTarget>,
    pub(super) view: Entity<GameChooserView>,
}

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

pub(super) enum DialogState {
    Save(SaveQuestion),
    CloseTab(TabId),
    Quit { changed: Vec<TabId> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PendingClose {
    Tab(TabId),
    Quit,
}

/// The root view of the Kingfisher window.
pub struct Workspace {
    services: Services,
    tabs: Tabs,
    focus_handle: FocusHandle,
    start_page: Entity<StartPageView>,
    tab_bar: Entity<TabBarView>,
    decision_dialog: Entity<DecisionDialogView>,
    chooser: Option<ChooserState>,
    dialog: Option<DialogState>,
    active_view: Option<(TabId, Entity<EditGameView>)>,
    active_slot: Option<std::rc::Rc<std::cell::RefCell<Option<crate::edit_game::GameSnapshot>>>>,
    active_analysis: Option<ActiveAnalysis>,
    activating: HashSet<TabId>,
    saving: HashMap<TabId, usize>,
    pending_closes: VecDeque<PendingClose>,
    quit_queue: VecDeque<TabId>,
    quit_running: bool,
    auto_savers: HashMap<TabId, AutoSave>,
    auto_save_setting: AutoSaveSetting,
    auto_inflight: HashMap<TabId, SaveRequest>,
    recent: RecentFiles,
    recent_entries: Vec<RecentEntry>,
    engines: Vec<EngineBinary>,
    init_done: bool,
    launch_paths: Vec<PathBuf>,
    session: WriteSession,
    flush_after_quit: bool,
    window_handle: Option<AnyWindowHandle>,
    problems: VecDeque<Problem>,
    next_job: u64,
    timer_task: Task<()>,
}

impl Workspace {
    fn emit_problem(&mut self, problem: Problem, cx: &mut Context<Self>) {
        self.problems.push_back(problem);
        cx.notify();
    }

    fn dismiss_problem(&mut self, cx: &mut Context<Self>) {
        self.problems.pop_front();
        cx.notify();
    }

    fn push_pending_close(&mut self, pending: PendingClose) {
        let duplicate = self.pending_closes.contains(&pending)
            || (pending == PendingClose::Quit && self.pending_closes.contains(&PendingClose::Quit));
        if !duplicate {
            self.pending_closes.push_back(pending);
        }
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
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
    });
    let bounds =
        cx.update(|cx| Bounds::centered(None, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)), cx));
    let mut options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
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
        workspace.update(cx, |workspace, _| {
            workspace.window_handle = Some(window_handle);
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
    opening.await.map_err(|error| OpenWindowError {
        source: error.into(),
    })
}
