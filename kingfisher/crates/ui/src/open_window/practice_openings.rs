//! Connecting the opening practice flow to one window activity tab.

mod compare_games;
mod open_position;
mod run_practice;
mod write_progress;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable, WeakEntity};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::practice_openings::{
    PracticeSettings, PracticeStore, PracticeTab, PracticeTime, PracticeViewState, RecentRepertoire,
};
use kingfisher_app::remember_choice::ChoiceStore;
use kingfisher_app::restore_session::ActivityGame;
use kingfisher_app::run_jobs::Cancel;

use super::describe_activity::{ActivityFlushError, Closing, TabActivity};
use super::start_environment::SpawnJobs;
use super::start_workspace::defer_update;
use super::{EngineListing, Workspace};
use crate::practice_openings::{
    ChooseRepertoireState, ChooseRepertoireView, PracticeAccess, PracticeOpeningsView,
    practice_error_problem,
};
use crate::translate_text::Language;

/// The practice settings shared by all practice tabs.
#[derive(Clone)]
pub(super) struct PracticeShared {
    settings: Arc<Mutex<PracticeSettings>>,
}

impl PracticeShared {
    pub(super) fn load(choices: &dyn ChoiceStore) -> Self {
        Self {
            settings: Arc::new(Mutex::new(PracticeSettings::load(choices).0)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, PracticeSettings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
struct PracticeState {
    tab: PracticeTab,
    /// Stops the comparison with games that was started last.
    comparing: Cancel,
    visible: bool,
    closed: bool,
}

/// What the callbacks of one practice tab share.
///
/// The state sits behind a lock because the last write finishes on whichever
/// thread waits for the closing window.
#[derive(Clone)]
struct PracticeLink {
    tab_id: TabId,
    state: Arc<Mutex<PracticeState>>,
    /// Held during a write, so that an older one never lands after a newer one.
    writing: Arc<futures_util::lock::Mutex<()>>,
    shared: PracticeShared,
    workspace: WeakEntity<Workspace>,
    store: Arc<dyn PracticeStore>,
    now: Arc<dyn Fn() -> PracticeTime + Send + Sync>,
    clock: Arc<dyn Fn() -> Duration + Send + Sync>,
    jobs: Arc<dyn SpawnJobs>,
}

impl PracticeLink {
    fn lock(&self) -> MutexGuard<'_, PracticeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state while the tab is open, `None` once it closed.
    fn open_state(&self) -> Option<MutexGuard<'_, PracticeState>> {
        Some(self.lock()).filter(|state| !state.closed)
    }

    fn snapshot(&self) -> Option<PracticeViewState> {
        let now = (self.now)();
        Some(self.open_state()?.tab.flow_mut()?.snapshot(now))
    }

    fn choice(&self, language: Language) -> ChooseRepertoireState {
        let entry = |entry: &RecentRepertoire| (entry.path().to_path_buf(), entry.color());
        let recent = self.shared.lock().recent().iter().map(entry).collect();
        let state = self.lock();
        ChooseRepertoireState {
            recent,
            opening: state.tab.opening().map(Path::to_path_buf),
            problem: state
                .tab
                .error()
                .map(|error| practice_error_problem(language, error)),
        }
    }
}

pub(super) struct PracticeActivity {
    link: PracticeLink,
    choose_view: Entity<ChooseRepertoireView>,
    practice_view: Entity<PracticeOpeningsView>,
}

impl PracticeActivity {
    /// Opens the tab with `repertoire` or the one practised last.
    pub(super) fn open(
        tab_id: TabId,
        workspace: &mut Workspace,
        repertoire: Option<PathBuf>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let link = PracticeLink {
            tab_id,
            state: Arc::default(),
            writing: Arc::default(),
            shared: workspace.practice.clone(),
            workspace: cx.weak_entity(),
            store: Arc::clone(&workspace.services.practice.store),
            now: Arc::clone(&workspace.services.practice.now),
            clock: Arc::clone(&workspace.services.workspace.clock),
            jobs: Arc::clone(&workspace.services.workspace.jobs),
        };
        if let Some(path) = repertoire.or_else(|| workspace.last_repertoire()) {
            workspace.open_repertoire(&link, path, cx);
        }
        Self {
            choose_view: create_choose_view(&link, cx),
            practice_view: create_practice_view(&link, cx),
            link,
        }
    }

    fn practises(&self) -> bool {
        self.link.lock().tab.flow().is_some()
    }

    fn set_visible(&self, visible: bool, cx: &mut App) {
        {
            let Some(mut state) = self.link.open_state() else {
                return;
            };
            if state.visible == visible {
                return;
            }
            state.visible = visible;
            state.tab.plan_next((self.link.clock)(), visible);
            if let Some(flow) = state.tab.flow_mut().filter(|_| visible) {
                flow.reload();
            }
        }
        let link = self.link.clone();
        defer_update(cx, self.link.workspace.clone(), move |workspace, cx| {
            workspace.continue_practice(&link, cx);
        });
    }
}

fn create_choose_view(
    link: &PracticeLink,
    cx: &mut Context<Workspace>,
) -> Entity<ChooseRepertoireView> {
    let link = link.clone();
    cx.new(|cx| {
        let handler = move |event, cx: &mut App| {
            let sent = link.clone();
            defer_update(cx, link.workspace.clone(), move |workspace, cx| {
                workspace.on_choose_repertoire_event(&sent, event, cx);
            });
        };
        ChooseRepertoireView::new(handler, cx)
    })
}

fn create_practice_view(
    link: &PracticeLink,
    cx: &mut Context<Workspace>,
) -> Entity<PracticeOpeningsView> {
    let (read, update, events) = (link.clone(), link.clone(), link.clone());
    let access = PracticeAccess::new(
        move |_| read.snapshot(),
        move |cx, action| {
            let applied = update.workspace.update(cx, |workspace, cx| {
                workspace.apply_practice_action(&update, *action, cx)
            });
            applied.unwrap_or(Ok(None))
        },
    );
    cx.new(|cx| {
        let mut view = PracticeOpeningsView::new(access, cx);
        view.set_event_handler(move |event, cx| {
            let link = events.clone();
            defer_update(cx, events.workspace.clone(), move |workspace, cx| {
                workspace.on_practice_event(&link, event, cx);
            });
        });
        view
    })
}

impl TabActivity for PracticeActivity {
    fn view(&self) -> AnyView {
        if self.practises() {
            self.practice_view.clone().into()
        } else {
            self.choose_view.clone().into()
        }
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.practises() {
            self.practice_view.read(cx).focus_handle(cx)
        } else {
            self.choose_view.read(cx).focus_handle(cx)
        }
    }

    fn shown(&mut self, cx: &mut App) {
        self.set_visible(true, cx);
        self.reload(cx);
    }

    fn hidden(&mut self, cx: &mut App) {
        self.set_visible(false, cx);
    }

    fn reload(&mut self, cx: &mut App) {
        if self.practises() {
            self.practice_view.update(cx, PracticeOpeningsView::refresh);
        } else {
            let state = self.link.choice(Language::current(cx));
            self.choose_view
                .update(cx, |view, cx| view.set_state(state, cx));
        }
    }

    fn tick(&mut self, cx: &mut App) {
        let link = self.link.clone();
        defer_update(cx, self.link.workspace.clone(), move |workspace, cx| {
            workspace.tick_practice(&link, cx);
        });
    }

    fn next_deadline(&self, _cx: &App) -> Option<Duration> {
        let state = self.link.open_state().filter(|state| state.visible)?;
        state
            .tab
            .next_change((self.link.clock)(), (self.link.now)())
    }

    fn begin_flush(
        &mut self,
        _cx: &mut App,
    ) -> Option<BoxFuture<'static, Result<(), ActivityFlushError>>> {
        let unsaved = self.link.open_state()?.tab.flow()?.has_unsaved();
        unsaved.then(|| self.link.flush_progress())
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
        self.link.lock().tab.uses_file(path)
    }

    fn file_renamed(&mut self, from: &Path, to: &Path, _cx: &mut App) {
        if let Some(flow) = self.link.lock().tab.flow_mut() {
            flow.rename_path(from, to);
        }
    }

    fn engines_changed(&mut self, _engines: &[EngineListing], _cx: &mut App) {}

    fn close(self: Box<Self>, cx: &mut App) -> BoxFuture<'static, ()> {
        {
            let mut state = self.link.lock();
            state.closed = true;
            state.comparing.cancel();
        }
        self.link.finish_progress(cx)
    }
}
