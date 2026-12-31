//! Connecting the puzzle solving and import flows to one window activity tab.

mod apply_puzzle_action;
mod arrange_puzzle_tab;
mod save_puzzle_session;
mod choose_puzzle_paths;
mod render_puzzle_views;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{AnyView, App, Context, Entity, Focusable, Window, WeakEntity};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::Orientation;
use kingfisher_app::import_puzzles::{
    ImportAction, ImportEffect, ImportPuzzlesFlow, ImportSnapshot,
};
use kingfisher_app::solve_puzzles::{
    PuzzleAction, PuzzleEffect, PuzzleSnapshot, SolvePuzzles,
};

use super::describe_activity::{ActivityFlushError, Closing, TabActivity};
use super::start_environment::{PuzzleRuntime, SpawnJobs};
use super::Workspace;
use crate::import_puzzles::ImportPuzzlesView;
use crate::solve_puzzles::SolvePuzzlesView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PuzzleScreen {
    Solve,
    Import,
}

pub(super) struct PuzzleState {
    pub(super) flow: SolvePuzzles,
    pub(super) import: ImportPuzzlesFlow,
    pub(super) screen: PuzzleScreen,
    pub(super) visible: bool,
    pub(super) closed: bool,
}

#[derive(Clone)]
pub(super) struct PuzzleLink {
    pub(super) tab_id: TabId,
    pub(super) state: Arc<Mutex<PuzzleState>>,
    pub(super) solve_slot: Arc<Mutex<Option<Arc<PuzzleSnapshot>>>>,
    pub(super) import_slot: Arc<Mutex<Option<Arc<ImportSnapshot>>>>,
    pub(super) solve_view: Rc<RefCell<Option<WeakEntity<SolvePuzzlesView>>>>,
    pub(super) import_view: Rc<RefCell<Option<WeakEntity<ImportPuzzlesView>>>>,
    pub(super) workspace: WeakEntity<Workspace>,
    pub(super) clock: Arc<dyn Fn() -> Duration + Send + Sync>,
    pub(super) jobs: Arc<dyn SpawnJobs>,
    pub(super) runtime: Arc<dyn PuzzleRuntime>,
}

impl PuzzleLink {
    pub(super) fn now(&self) -> Duration {
        (self.clock)()
    }

    fn flusher(&self) -> save_puzzle_session::PuzzleFlusher {
        save_puzzle_session::PuzzleFlusher {
            state: Arc::clone(&self.state),
            solve_slot: Arc::clone(&self.solve_slot),
            jobs: Arc::clone(&self.jobs),
            clock: Arc::clone(&self.clock),
        }
    }
}

pub(super) struct PuzzleActivity {
    pub(super) link: PuzzleLink,
    solve_view: Entity<SolvePuzzlesView>,
    import_view: Entity<ImportPuzzlesView>,
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub(super) fn lock_apply_puzzle(
    link: &PuzzleLink,
    action: PuzzleAction,
    now: Duration,
) -> Option<(Vec<PuzzleEffect>, Arc<PuzzleSnapshot>, Option<String>)> {
    let mut state = lock(&link.state);
    if state.closed {
        return None;
    }
    let effects = state.flow.apply(action, now);
    let snapshot = state.flow.snapshot();
    *lock(&link.solve_slot) = Some(Arc::clone(&snapshot));
    let mut kept = Vec::new();
    let mut open_game = None;
    for effect in effects {
        match effect {
            PuzzleEffect::OpenGame { pgn } => open_game = Some(pgn),
            other => kept.push(other),
        }
    }
    Some((kept, snapshot, open_game))
}

pub(super) fn lock_apply_import(
    link: &PuzzleLink,
    action: ImportAction,
    now: Duration,
) -> Option<(Arc<ImportSnapshot>, Vec<ImportEffect>)> {
    let mut state = lock(&link.state);
    if state.closed {
        return None;
    }
    let effects = state.import.apply(action, now);
    let snapshot = state.import.snapshot();
    *lock(&link.import_slot) = Some(Arc::clone(&snapshot));
    Some((snapshot, effects))
}

struct PuzzleFlows {
    solve: SolvePuzzles,
    import: ImportPuzzlesFlow,
    initial_database: Option<std::path::PathBuf>,
}

fn create_puzzle_flows(
    workspace: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> PuzzleFlows {
    let services = &workspace.services;
    let store = Arc::clone(&services.workspace.choices);
    let databases = Arc::clone(&services.puzzles.databases);
    let sessions = Arc::clone(&services.puzzles.sessions);
    let importer = Arc::clone(&services.puzzles.importer);
    let mut solve = SolvePuzzles::new(databases, sessions).with_store(Arc::clone(&store));
    let loaded = solve.load_settings(store.as_ref());
    if loaded.replaced {
        workspace.emit_puzzle_settings_reset(cx);
    }
    let initial_database = solve.settings().last_database.clone();
    PuzzleFlows {
        solve,
        import: ImportPuzzlesFlow::new(importer),
        initial_database,
    }
}

impl PuzzleActivity {
    pub(super) fn open(
        tab_id: TabId,
        workspace: &mut Workspace,
        reopen: bool,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let flows = create_puzzle_flows(workspace, cx);
        let services = &workspace.services;
        let jobs = Arc::clone(&services.workspace.jobs);
        let clock = Arc::clone(&services.workspace.clock);
        let runtime = Arc::clone(&services.puzzles.runtime);
        let solve_snapshot = flows.solve.snapshot();
        let import_snapshot = flows.import.snapshot();
        let state = Arc::new(Mutex::new(PuzzleState {
            flow: flows.solve,
            import: flows.import,
            screen: PuzzleScreen::Solve,
            visible: false,
            closed: false,
        }));
        let solve_slot = Arc::new(Mutex::new(Some(solve_snapshot)));
        let import_slot = Arc::new(Mutex::new(Some(import_snapshot)));
        let solve_views = Rc::new(RefCell::new(None));
        let import_views = Rc::new(RefCell::new(None));
        let link = PuzzleLink {
            tab_id,
            state,
            solve_slot,
            import_slot,
            solve_view: Rc::clone(&solve_views),
            import_view: Rc::clone(&import_views),
            workspace: cx.weak_entity(),
            clock,
            jobs,
            runtime,
        };
        let solve_view = render_puzzle_views::create_solve_view(&link, cx);
        let import_view = render_puzzle_views::create_import_view(&link, cx);
        *solve_views.borrow_mut() = Some(solve_view.downgrade());
        *import_views.borrow_mut() = Some(import_view.downgrade());
        let activity = Self {
            link,
            solve_view,
            import_view,
        };
        if reopen {
            activity.open_initial(flows.initial_database, workspace, cx);
        }
        activity
    }

    fn open_initial(
        &self,
        database: Option<std::path::PathBuf>,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) {
        let Some(path) = database else {
            return;
        };
        let now = self.link.now();
        drop(workspace.apply_puzzle_action(
            &self.link,
            PuzzleAction::OpenDatabase(path),
            now,
            cx,
        ));
        self.reload_current(cx);
    }

    fn reload_current(&self, cx: &mut App) {
        match lock(&self.link.state).screen {
            PuzzleScreen::Solve => self.link.reload_solve(cx),
            PuzzleScreen::Import => self.link.reload_import(cx),
        }
    }
}

impl TabActivity for PuzzleActivity {
    fn view(&self) -> AnyView {
        match lock(&self.link.state).screen {
            PuzzleScreen::Solve => self.solve_view.clone().into(),
            PuzzleScreen::Import => self.import_view.clone().into(),
        }
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        match lock(&self.link.state).screen {
            PuzzleScreen::Solve => {
                let handle = self.solve_view.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            PuzzleScreen::Import => {
                let handle = self.import_view.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
        }
    }

    fn shown(&mut self, cx: &mut App) {
        let now = self.link.now();
        {
            let mut state = lock(&self.link.state);
            if state.closed {
                return;
            }
            if !state.visible {
                state.visible = true;
                let _ = state.flow.apply(PuzzleAction::Resume, now);
                let snapshot = state.flow.snapshot();
                *lock(&self.link.solve_slot) = Some(snapshot);
            }
        }
        self.reload_current(cx);
    }

    fn hidden(&mut self, _cx: &mut App) {
        let now = self.link.now();
        let mut state = lock(&self.link.state);
        if state.closed || !state.visible {
            return;
        }
        state.visible = false;
        let _ = state.flow.apply(PuzzleAction::Pause, now);
        let snapshot = state.flow.snapshot();
        *lock(&self.link.solve_slot) = Some(snapshot);
    }

    fn tick(&mut self, cx: &mut App) {
        let now = self.link.now();
        let (effects, visible) = {
            let mut state = lock(&self.link.state);
            if state.closed {
                return;
            }
            let effects = state.flow.apply(PuzzleAction::Timer, now);
            let snapshot = state.flow.snapshot();
            *lock(&self.link.solve_slot) = Some(snapshot);
            (effects, state.visible && state.screen == PuzzleScreen::Solve)
        };
        if !effects.is_empty() {
            let link = self.link.clone();
            let weak = link.workspace.clone();
            cx.defer(move |cx| {
                drop(weak.update(cx, |workspace, cx| {
                    workspace.run_puzzle_effects(&link, effects, cx);
                }));
            });
        }
        if visible {
            self.link.reload_solve(cx);
        }
    }

    fn next_deadline(&self, _cx: &App) -> Option<Duration> {
        let state = lock(&self.link.state);
        if state.closed {
            return None;
        }
        state.flow.next_deadline()
    }

    fn begin_flush(
        &mut self,
        _cx: &mut App,
    ) -> Option<BoxFuture<'static, Result<(), ActivityFlushError>>> {
        let pending = {
            let state = lock(&self.link.state);
            !state.closed && state.flow.is_session_pending()
        };
        pending.then(|| self.link.flusher().flush_all())
    }

    fn closing(&mut self, _cx: &mut App) -> Closing {
        Closing::Ready
    }

    fn end_closing(&mut self, _cx: &mut App) -> Closing {
        Closing::Ready
    }

    fn unfinished_game(&self, _cx: &App) -> Option<kingfisher_domain::game_tree::GameTree> {
        None
    }

    fn orientation(&self, _cx: &App) -> Orientation {
        Orientation::White
    }

    fn is_idle(&self, _cx: &App) -> bool {
        let state = lock(&self.link.state);
        !state.closed && !state.import.is_running() && state.flow.database().is_some()
    }

    fn engines_changed(&mut self, _engines: &[super::EngineListing], _cx: &mut App) {}

    fn close(self: Box<Self>, cx: &mut App) -> BoxFuture<'static, ()> {
        let now = self.link.now();
        {
            let mut state = lock(&self.link.state);
            state.closed = true;
            state.visible = false;
            let _ = state.import.apply(ImportAction::Cancel, now);
        }
        let flusher = self.link.flusher();
        let (done_sender, done_receiver) = futures_channel::oneshot::channel();
        cx.spawn(async move |_| {
            let _ = flusher.flush_all().await;
            flusher.close_database();
            let _ = done_sender.send(());
        })
        .detach();
        Box::pin(async move {
            if done_receiver.await.is_err() {}
        })
    }
}
