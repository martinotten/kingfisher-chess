//! Connecting the play engine flow to a window activity tab.

mod apply_play_action;
mod arrange_play_tab;
mod connect_play_link;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyView, App, AppContext as _, Context, Entity, Focusable, WeakEntity, Window};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::{EditedGame, GameOrigin, Orientation};
use kingfisher_app::play_engine::{PlayClosing, PlaySettings, PlayTab, Timestamp};
use kingfisher_app::remember_choice::{ChoiceStore, StoreError};
use shakmaty::Color;

use super::describe_activity::{Closing, ClosingQuestion, EngineListing, TabActivity};
use super::save_ordered::StoredChoice;
use super::{PlayRuntime, Workspace};
use crate::play_engine::{PlayAccess, PlayEngineView, PlayEvent};

const PLAY_SETTINGS_KEY: &str = "play_engine.settings";

struct SavedPlaySettings(PlaySettings);

impl StoredChoice for SavedPlaySettings {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.0.save(store)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(Self(self.0.clone()))
    }
}

pub(super) struct PlayState {
    tab: Option<PlayTab>,
    closed: bool,
}

#[derive(Clone)]
pub(super) struct PlayLink {
    tab_id: TabId,
    state: Rc<RefCell<PlayState>>,
    slot: Rc<RefCell<Option<kingfisher_app::play_engine::PlaySnapshot>>>,
    view: Rc<RefCell<Option<WeakEntity<PlayEngineView>>>>,
    workspace: WeakEntity<Workspace>,
    runtime: Arc<dyn PlayRuntime>,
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
}

pub(super) struct PlayActivity {
    pub(super) link: PlayLink,
    view: Entity<PlayEngineView>,
}

impl PlayActivity {
    pub(super) fn open(
        tab_id: TabId,
        workspace: &mut Workspace,
        fen: Option<String>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let engines = workspace.play_engine_choices();
        let store = workspace.services.workspace.choices.as_ref();
        let (tab, _replaced) = match fen {
            Some(fen) => PlayTab::load_at_fen(store, engines, fen),
            None => PlayTab::load(store, engines),
        };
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
            clock: Arc::clone(&workspace.services.workspace.clock),
            today: Arc::clone(&workspace.services.play.today),
        };
        link.store_snapshot(link.snapshot());
        let read_slot = Rc::clone(&slot);
        let update_link = link.clone();
        let access = PlayAccess::new(
            move |_| read_slot.borrow().clone(),
            move |cx, action| apply_play_action::apply(&update_link, action, cx),
        );
        let event_weak = link.workspace.clone();
        let view = cx.new(|cx| {
            let mut view = PlayEngineView::new(access, cx);
            view.set_event_handler(move |event, cx| on_play_event(&event_weak, event, cx));
            view
        });
        *view_slot.borrow_mut() = Some(view.downgrade());
        Self { link, view }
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

    fn shown(&mut self, cx: &mut App) {
        self.link.reload_view(cx);
    }

    fn closing(&mut self, _cx: &mut App) -> Closing {
        let state = self.link.state.borrow();
        let Some(tab) = state.tab.as_ref() else {
            return Closing::Ready;
        };
        match tab.closing() {
            PlayClosing::Ready => Closing::Ready,
            PlayClosing::AskRunning => Closing::Ask(ClosingQuestion::RunningGame),
            PlayClosing::HandOver(tree) => {
                Closing::HandOver(Box::new(edited_from_tree(*tree, orientation_of(tab))))
            }
        }
    }

    fn end_closing(&mut self, _cx: &mut App) -> Closing {
        let state = self.link.state.borrow();
        let Some(tab) = state.tab.as_ref() else {
            return Closing::Ready;
        };
        match tab.end() {
            PlayClosing::Ready => Closing::Ready,
            PlayClosing::AskRunning => Closing::Ask(ClosingQuestion::RunningGame),
            PlayClosing::HandOver(tree) => {
                Closing::HandOver(Box::new(edited_from_tree(*tree, orientation_of(tab))))
            }
        }
    }

    fn unfinished_game(&self, _cx: &App) -> Option<kingfisher_domain::game_tree::GameTree> {
        let state = self.link.state.borrow();
        state.tab.as_ref().and_then(PlayTab::unfinished_game)
    }

    fn orientation(&self, _cx: &App) -> Orientation {
        let state = self.link.state.borrow();
        let bottom = state
            .tab
            .as_ref()
            .map_or(Color::White, PlayTab::bottom_color);
        if bottom == Color::Black {
            Orientation::Black
        } else {
            Orientation::White
        }
    }

    fn is_idle(&self, _cx: &App) -> bool {
        let state = self.link.state.borrow();
        state.tab.as_ref().is_some_and(PlayTab::is_idle)
    }

    fn engines_changed(&mut self, engines: &[EngineListing], _cx: &mut App) {
        let choices = engines
            .iter()
            .map(|engine| kingfisher_app::play_engine::EngineChoice {
                name: engine.name.clone(),
                binary: engine.binary.clone(),
            })
            .collect();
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
    }

    fn close(self: Box<Self>, _cx: &mut App) -> futures_util::future::BoxFuture<'static, ()> {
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

pub(super) fn orientation_of(tab: &PlayTab) -> Orientation {
    if tab.bottom_color() == Color::Black {
        Orientation::Black
    } else {
        Orientation::White
    }
}

fn on_play_event(weak: &WeakEntity<Workspace>, event: PlayEvent, cx: &mut App) {
    match event {
        PlayEvent::InstallEngine => drop(weak.update(cx, |workspace, cx| {
            workspace.show_page(super::Page::Engines, cx);
        })),
    }
}

pub(super) fn edited_from_tree(
    tree: kingfisher_domain::game_tree::GameTree,
    orientation: Orientation,
) -> EditedGame {
    let mut game = EditedGame::from_restored(tree, GameOrigin::New, true);
    game.set_orientation(orientation);
    game
}

pub(super) fn save_settings(
    workspace: &mut Workspace,
    settings: PlaySettings,
    cx: &mut Context<Workspace>,
) {
    workspace.save_setting_in_order(PLAY_SETTINGS_KEY, Box::new(SavedPlaySettings(settings)), cx);
}
