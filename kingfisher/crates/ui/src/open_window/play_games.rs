//! Connecting the play engine flow to a window activity tab.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{AnyView, App, AppContext as _, Context, Entity, Focusable, WeakEntity, Window};
use kingfisher_app::arrange_tabs::{ActivityKind, TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin};
use kingfisher_app::play_engine::{
    BackgroundEvent, EngineChoice, GameEvents, OpeningBookFiles, PlayAction, PlayEffects,
    PlayError, PlaySessionId, PlaySnapshot, PlayStart, PlayTab, StartedGame, Timestamp,
};
use kingfisher_app::run_engine::EngineLauncher;
use kingfisher_domain::game_tree::GameTree;

use super::describe_activity::{Closing, ClosingQuestion, TabActivity};
use super::{PlayRequest, PlayRuntime, Workspace};
use crate::play_engine::{PlayAccess, PlayEngineView, PlayEvent};

pub(super) struct PlayState {
    tab: Option<PlayTab>,
    closed: bool,
}

#[derive(Clone)]
struct PlayLink {
    tab_id: TabId,
    state: Rc<RefCell<PlayState>>,
    slot: Rc<RefCell<Option<PlaySnapshot>>>,
    view: Rc<RefCell<Option<WeakEntity<PlayEngineView>>>>,
    workspace: WeakEntity<Workspace>,
    runtime: Arc<dyn PlayRuntime>,
    launcher: Arc<dyn EngineLauncher>,
    books: Arc<dyn OpeningBookFiles>,
    clock: Arc<dyn Fn() -> Duration + Send + Sync>,
    today: Arc<dyn Fn() -> String + Send + Sync>,
}

impl PlayLink {
    fn now(&self) -> Timestamp {
        Timestamp((self.clock)().as_millis() as u64)
    }

    fn date(&self) -> String {
        (self.today)()
    }

    fn snapshot(&self) -> Option<PlaySnapshot> {
        let state = self.state.borrow();
        state.tab.as_ref().map(|tab| tab.snapshot(self.now()))
    }

    fn store_snapshot(&self, snapshot: Option<PlaySnapshot>) {
        *self.slot.borrow_mut() = snapshot;
    }

    fn reload_view(&self, cx: &mut App) {
        let Some(weak) = self.view.borrow().clone() else {
            return;
        };
        if let Some(view) = weak.upgrade() {
            view.update(cx, |view, cx| view.reload(cx));
        }
    }

    fn remember_closing(&self, future: BoxFuture<'static, ()>, cx: &mut App) {
        let _ = self
            .workspace
            .update(cx, |workspace, _| workspace.active.remember_closing(future));
    }
}

pub(super) struct PlayActivity {
    link: PlayLink,
    view: Entity<PlayEngineView>,
}

impl PlayActivity {
    fn open(tab_id: TabId, workspace: &mut Workspace, cx: &mut Context<Workspace>) -> Self {
        let engines = workspace.play_engine_choices();
        let (tab, _replaced) =
            PlayTab::load(workspace.services.workspace.choices.as_ref(), engines);
        let state = Rc::new(RefCell::new(PlayState {
            tab: Some(tab),
            closed: false,
        }));
        let slot = Rc::new(RefCell::new(None));
        let view_slot = Rc::new(RefCell::new(None));
        let link = PlayLink {
            tab_id,
            state,
            slot: Rc::clone(&slot),
            view: Rc::clone(&view_slot),
            workspace: cx.weak_entity(),
            runtime: Arc::clone(&workspace.services.play.runtime),
            launcher: Arc::clone(&workspace.services.play.launcher),
            books: Arc::clone(&workspace.services.play.books),
            clock: Arc::clone(&workspace.services.workspace.clock),
            today: Arc::clone(&workspace.services.play.today),
        };
        link.store_snapshot(link.snapshot());
        let read_slot = Rc::clone(&slot);
        let update_link = link.clone();
        let access = PlayAccess::new(
            move |_| read_slot.borrow().clone(),
            move |cx, action| apply_play_action(&update_link, action, cx),
        );
        let event_weak = link.workspace.clone();
        let view = cx.new(|cx| {
            let mut view = PlayEngineView::new(access, cx);
            view.set_event_handler(move |event, cx| {
                if matches!(event, PlayEvent::InstallEngine) {
                    drop(event_weak.update(cx, |workspace, cx| {
                        workspace.show_page(super::Page::Engines, cx);
                    }));
                }
            });
            view
        });
        *view_slot.borrow_mut() = Some(view.downgrade());
        Self { link, view }
    }
}

fn action_changes_session(action: &PlayAction) -> bool {
    !matches!(
        action,
        PlayAction::EditSetup(_) | PlayAction::Flip | PlayAction::Tick
    )
}

fn apply_play_action(
    link: &PlayLink,
    action: &PlayAction,
    cx: &mut App,
) -> Result<Option<PlaySnapshot>, PlayError> {
    let now = link.now();
    let date = link.date();
    let (effects, snapshot) = {
        let mut state = link.state.borrow_mut();
        if state.closed {
            return Ok(None);
        }
        let Some(tab) = state.tab.as_mut() else {
            link.store_snapshot(None);
            return Ok(None);
        };
        let effects = tab.apply(action, now, &date)?;
        (effects, tab.snapshot(now))
    };
    link.store_snapshot(Some(snapshot.clone()));
    run_play_effects(link, action, effects, now, cx);
    Ok(Some(snapshot))
}

fn run_play_effects(
    link: &PlayLink,
    action: &PlayAction,
    effects: PlayEffects,
    now: Timestamp,
    cx: &mut App,
) {
    if let Some(settings) = effects.settings {
        let _ = link.workspace.update(cx, |workspace, cx| {
            workspace.save_play_settings_in_order(settings, cx);
        });
    }
    if let Some(game) = effects.close_game {
        let stopped = link.runtime.close_game(game);
        link.remember_closing(stopped, cx);
    }
    if let Some(tree) = effects.hand_over {
        let selected = matches!(action, PlayAction::Analyse);
        let _ = link.workspace.update(cx, |workspace, cx| {
            workspace.play_hand_over(link.tab_id, tree, selected, cx);
        });
    }
    if let Some(start) = effects.start {
        spawn_play_start(link, start, now, cx);
    }
    if action_changes_session(action) {
        let _ = link.workspace.update(cx, |workspace, cx| {
            workspace.after_play_changed(cx);
        });
    }
}

fn spawn_play_start(link: &PlayLink, start: PlayStart, now: Timestamp, cx: &mut App) {
    let request = PlayRequest {
        setup: start.setup,
        launcher: Arc::clone(&link.launcher),
        books: Arc::clone(&link.books),
        cancel: start.cancel,
        now,
    };
    let future = link.runtime.start(request);
    let session = start.session;
    let job_link = link.clone();
    let workspace = link.workspace.clone();
    cx.spawn(async move |cx| {
        let result = future.await;
        match workspace.upgrade() {
            Some(_) => {
                let _ = workspace.update(cx, |workspace, cx| {
                    workspace.complete_play_start(&job_link, session, result, cx);
                });
            }
            None => {
                if let Ok(started) = result {
                    let _ = job_link.runtime.close_game(started.game).await;
                }
            }
        }
    })
    .detach();
}

impl PlayActivity {
    fn finish_events(
        link: PlayLink,
        session: PlaySessionId,
        mut events: GameEvents,
        cx: &mut Context<Workspace>,
    ) {
        let workspace = link.workspace.clone();
        cx.spawn(async move |_, cx| {
            while let Some(event) = events.next().await {
                let alive = workspace
                    .update(cx, |workspace, cx| {
                        workspace.apply_play_background(&link, session, event, cx)
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }
}

impl TabActivity for PlayActivity {
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.view.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn closing(&mut self, cx: &mut App) -> Closing {
        let _ = cx;
        let state = self.link.state.borrow();
        let Some(tab) = state.tab.as_ref() else {
            return Closing::Ready;
        };
        if !tab.has_moves() {
            return Closing::Ready;
        }
        if let Some(tree) = tab.hand_over_tree() {
            return Closing::HandOver(edited_from_tree(tree));
        }
        if tab.closing_needs_question() {
            Closing::Ask(ClosingQuestion::RunningGame)
        } else {
            Closing::Ready
        }
    }

    fn end_closing(&mut self, cx: &mut App) -> Closing {
        let _ = cx;
        let state = self.link.state.borrow();
        let Some(tab) = state.tab.as_ref() else {
            return Closing::Ready;
        };
        match tab.game_tree() {
            Some(tree) if tab.has_moves() => Closing::HandOver(edited_from_tree(tree)),
            _ => Closing::Ready,
        }
    }

    fn unfinished_game(&self, _cx: &App) -> Option<GameTree> {
        let state = self.link.state.borrow();
        let tab = state.tab.as_ref()?;
        if state.closed || !tab.has_moves() {
            return None;
        }
        tab.game_tree()
    }

    fn engines_changed(&mut self, cx: &mut App) {
        let choices = self
            .link
            .workspace
            .read_with(cx, |workspace, _| workspace.play_engine_choices())
            .unwrap_or_default();
        let snapshot = {
            let mut state = self.link.state.borrow_mut();
            if state.closed {
                return;
            }
            let Some(tab) = state.tab.as_mut() else {
                return;
            };
            tab.set_engines(choices);
            tab.snapshot(self.link.now())
        };
        self.link.store_snapshot(Some(snapshot));
        self.link.reload_view(cx);
    }

    fn close(self: Box<Self>, _cx: &mut App) -> BoxFuture<'static, ()> {
        let tab = {
            let mut state = self.link.state.borrow_mut();
            state.closed = true;
            state.tab.take()
        };
        self.link.store_snapshot(None);
        match tab {
            Some(tab) => self.link.runtime.close(tab),
            None => Box::pin(async {}),
        }
    }
}

fn edited_from_tree(tree: GameTree) -> EditedGame {
    EditedGame::from_restored(tree, GameOrigin::New, true)
}

impl Workspace {
    pub(super) fn play_engine_choices(&self) -> Vec<EngineChoice> {
        self.install_flow
            .engines()
            .entries()
            .iter()
            .map(|engine| EngineChoice {
                name: engine.name().to_owned(),
                binary: engine.binary().clone(),
            })
            .collect()
    }

    pub(super) fn create_activity(
        &mut self,
        tab_id: TabId,
        kind: ActivityKind,
        cx: &mut Context<Self>,
    ) {
        if self.activities.contains_key(&tab_id) {
            return;
        }
        match kind {
            ActivityKind::PlayEngine => {
                let activity = PlayActivity::open(tab_id, self, cx);
                self.activities.insert(tab_id, Box::new(activity));
            }
        }
    }

    pub(super) fn ensure_activity(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.activities.contains_key(&tab_id) {
            return;
        }
        let kind = self.tabs.tab(tab_id).and_then(|tab| match tab.content() {
            TabContent::Activity(kind) => Some(*kind),
            _ => None,
        });
        if let Some(kind) = kind {
            self.create_activity(tab_id, kind, cx);
        }
    }

    pub(super) fn open_play_engine(&mut self, cx: &mut Context<Self>) {
        let active = self.tabs.active();
        let tab_id = match active {
            Some(id)
                if self
                    .tabs
                    .tab(id)
                    .is_some_and(|tab| matches!(tab.content(), TabContent::Start)) =>
            {
                drop(
                    self.tabs
                        .replace_content(id, TabContent::Activity(ActivityKind::PlayEngine)),
                );
                id
            }
            _ => self
                .tabs
                .open_new(TabContent::Activity(ActivityKind::PlayEngine)),
        };
        if self.pages.page() != super::Page::Board {
            self.pages.show(super::Page::Board);
        }
        self.create_activity(tab_id, ActivityKind::PlayEngine, cx);
        self.after_tabs_changed(cx);
        self.refresh_active_view(cx);
        self.focus_active(cx);
    }

    pub(super) fn play_hand_over(
        &mut self,
        anchor: TabId,
        tree: GameTree,
        selected: bool,
        cx: &mut Context<Self>,
    ) {
        let game = edited_from_tree(tree);
        let Ok(tab_id) = self
            .tabs
            .open_beside(anchor, TabContent::game(game), selected)
        else {
            return;
        };
        self.sync_tabs(cx);
        self.schedule_session(cx);
        if selected && self.tabs.active() == Some(tab_id) {
            self.refresh_active_view(cx);
            self.focus_active(cx);
        }
        cx.notify();
    }

    pub(super) fn after_play_changed(&mut self, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        self.schedule_session(cx);
        cx.notify();
    }

    fn complete_play_start(
        &mut self,
        link: &PlayLink,
        session: PlaySessionId,
        result: Result<StartedGame, PlayError>,
        cx: &mut Context<Self>,
    ) {
        let active = {
            let state = link.state.borrow();
            !state.closed && state.tab.is_some()
        };
        if !active {
            let close_game = result.ok().map(|started| started.game);
            self.finish_detached_start(link, close_game, cx);
            return;
        }
        let (accepted, events, snapshot, close_game) = {
            let mut state = link.state.borrow_mut();
            let Some(tab) = state.tab.as_mut() else {
                return;
            };
            let finished = tab.finish_start(session, result, link.now());
            let events = if finished.accepted {
                tab.take_events()
            } else {
                None
            };
            let snapshot = tab.snapshot(link.now());
            (finished.accepted, events, snapshot, finished.close)
        };
        link.store_snapshot(Some(snapshot));
        link.reload_view(cx);
        if let Some(game) = close_game {
            let stopped = link.runtime.close_game(game);
            link.remember_closing(stopped, cx);
        }
        if let Some(events) = events {
            PlayActivity::finish_events(link.clone(), session, events, cx);
        }
        if accepted {
            self.after_play_changed(cx);
        }
    }

    fn finish_detached_start(
        &mut self,
        link: &PlayLink,
        close_game: Option<kingfisher_app::play_engine::PlayGame>,
        cx: &mut Context<Self>,
    ) {
        if let Some(game) = close_game {
            let stopped = link.runtime.close_game(game);
            link.remember_closing(stopped, cx);
        }
    }

    fn apply_play_background(
        &mut self,
        link: &PlayLink,
        session: PlaySessionId,
        event: BackgroundEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let now = link.now();
        let snapshot = {
            let mut state = link.state.borrow_mut();
            if state.closed {
                return false;
            }
            let Some(tab) = state.tab.as_mut() else {
                return false;
            };
            if tab.apply_background(session, event, now).is_err() {
                return true;
            }
            tab.snapshot(now)
        };
        link.store_snapshot(Some(snapshot));
        link.reload_view(cx);
        self.after_play_changed(cx);
        true
    }
}
