//! Connecting the puzzle solving and import flows to one window activity tab.

mod apply_puzzle_action;
mod arrange_puzzle_tab;
mod choose_puzzle_paths;
mod render_puzzle_views;
mod run_puzzle_jobs;
mod save_puzzle_session;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{AnyView, App, Context, Entity, FocusHandle, Focusable, WeakEntity};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::import_puzzles::{ImportAction, ImportPuzzlesFlow};
use kingfisher_app::restore_session::ActivityGame;
use kingfisher_app::solve_puzzles::{PuzzleAction, SolvePuzzles};

use super::Workspace;
use super::describe_activity::{ActivityFlushError, Closing, TabActivity};
use super::start_environment::SpawnJobs;
use super::start_workspace::defer_update;
use crate::import_puzzles::ImportPuzzlesView;
use crate::solve_puzzles::SolvePuzzlesView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PuzzleScreen {
    Solve,
    Import,
}

struct PuzzleState {
    flow: SolvePuzzles,
    import: ImportPuzzlesFlow,
    screen: PuzzleScreen,
    /// The database asked for last; it may still be opening.
    requested: Option<PathBuf>,
    visible: bool,
    closed: bool,
}

/// What the callbacks of one puzzle tab share.
///
/// The state sits behind a lock because the last session write finishes on
/// whichever thread waits for the closing window.
#[derive(Clone)]
struct PuzzleLink {
    tab_id: TabId,
    state: Arc<Mutex<PuzzleState>>,
    workspace: WeakEntity<Workspace>,
    clock: Arc<dyn Fn() -> Duration + Send + Sync>,
    jobs: Arc<dyn SpawnJobs>,
}

impl PuzzleLink {
    fn now(&self) -> Duration {
        (self.clock)()
    }

    fn lock(&self) -> MutexGuard<'_, PuzzleState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the user solves puzzles meanwhile; an import must not take them away.
    fn is_solving(&self) -> bool {
        let state = self.lock();
        state.screen == PuzzleScreen::Solve && state.flow.database().is_some()
    }

    /// The state while the tab is open, `None` once it closed.
    fn open_state(&self) -> Option<MutexGuard<'_, PuzzleState>> {
        Some(self.lock()).filter(|state| !state.closed)
    }
}

pub(super) struct PuzzleActivity {
    link: PuzzleLink,
    solve_view: Entity<SolvePuzzlesView>,
    import_view: Entity<ImportPuzzlesView>,
}

impl PuzzleActivity {
    pub(super) fn open(
        tab_id: TabId,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let link = PuzzleLink {
            tab_id,
            state: Arc::new(Mutex::new(workspace.create_puzzle_state(cx))),
            workspace: cx.weak_entity(),
            clock: Arc::clone(&workspace.services.workspace.clock),
            jobs: Arc::clone(&workspace.services.workspace.jobs),
        };
        workspace.open_last_puzzles(&link, cx);
        Self {
            solve_view: render_puzzle_views::create_solve_view(&link, cx),
            import_view: render_puzzle_views::create_import_view(&link, cx),
            link,
        }
    }
}

impl TabActivity for PuzzleActivity {
    fn view(&self) -> AnyView {
        match self.link.lock().screen {
            PuzzleScreen::Solve => self.solve_view.clone().into(),
            PuzzleScreen::Import => self.import_view.clone().into(),
        }
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.link.lock().screen {
            PuzzleScreen::Solve => self.solve_view.read(cx).focus_handle(cx),
            PuzzleScreen::Import => self.import_view.read(cx).focus_handle(cx),
        }
    }

    fn shown(&mut self, cx: &mut App) {
        self.link.set_visible(true);
        self.reload(cx);
    }

    fn hidden(&mut self, _cx: &mut App) {
        self.link.set_visible(false);
    }

    fn reload(&mut self, cx: &mut App) {
        let screen = self.link.lock().screen;
        match screen {
            PuzzleScreen::Solve => self.solve_view.update(cx, SolvePuzzlesView::reload),
            PuzzleScreen::Import => self.import_view.update(cx, ImportPuzzlesView::reload),
        }
    }

    fn tick(&mut self, cx: &mut App) {
        let link = self.link.clone();
        defer_update(cx, self.link.workspace.clone(), move |workspace, cx| {
            drop(workspace.apply_puzzle_action(&link, PuzzleAction::Timer, cx));
        });
    }

    fn next_deadline(&self, _cx: &App) -> Option<Duration> {
        self.link.open_state()?.flow.next_deadline()
    }

    fn begin_flush(
        &mut self,
        _cx: &mut App,
    ) -> Option<BoxFuture<'static, Result<(), ActivityFlushError>>> {
        let pending = self.link.open_state()?.flow.is_session_pending();
        pending.then(|| self.link.flush_session())
    }

    fn closing(&mut self, _cx: &mut App) -> Closing {
        Closing::Ready
    }

    fn end_closing(&mut self, _cx: &mut App) -> Closing {
        Closing::Ready
    }

    fn unfinished_game(&self, _cx: &App) -> Option<ActivityGame> {
        None
    }

    fn is_reusable(&self, _cx: &App) -> bool {
        true
    }

    fn uses_file(&self, path: &Path) -> bool {
        let state = self.link.lock();
        state.requested.as_deref() == Some(path) || state.flow.database() == Some(path)
    }

    fn engines_changed(&mut self, _engines: &[super::EngineListing], _cx: &mut App) {}

    fn close(self: Box<Self>, cx: &mut App) -> BoxFuture<'static, ()> {
        {
            let mut state = self.link.lock();
            state.closed = true;
            drop(state.import.apply(ImportAction::Cancel, self.link.now()));
        }
        self.link.finish_session(cx)
    }
}
