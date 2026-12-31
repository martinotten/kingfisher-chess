//! Opening, selecting and handing over play activity tabs.

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::Orientation;
use kingfisher_app::play_engine::{
    BackgroundEvent, EngineChoice, PlayError, PlaySessionId, StartedGame,
};
use kingfisher_domain::game_tree::GameTree;

use super::super::Workspace;
use super::{PlayActivity, PlayLink, edited_from_tree};

pub(super) struct PlayHandOver {
    pub(super) anchor: TabId,
    pub(super) tree: GameTree,
    pub(super) orientation: Orientation,
    pub(super) selected: bool,
}

pub(super) struct PlayCompletion {
    pub(super) link: PlayLink,
    pub(super) session: PlaySessionId,
    pub(super) result: Result<StartedGame, PlayError>,
}

pub(super) struct PlayBackground {
    pub(super) link: PlayLink,
    pub(super) session: PlaySessionId,
    pub(super) event: BackgroundEvent,
}

impl Workspace {
    pub(in crate::open_window) fn play_engine_choices(&self) -> Vec<EngineChoice> {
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

    pub(super) fn play_hand_over(&mut self, hand: PlayHandOver, cx: &mut Context<Self>) {
        let game = edited_from_tree(hand.tree, hand.orientation);
        let Ok(tab_id) = self
            .tabs
            .open_beside(hand.anchor, TabContent::game(game), hand.selected)
        else {
            return;
        };
        self.sync_tabs(cx);
        self.schedule_session(cx);
        if hand.selected && self.tabs.active() == Some(tab_id) {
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

    pub(super) fn complete_play_start(
        &mut self,
        completion: PlayCompletion,
        cx: &mut Context<Self>,
    ) {
        let PlayCompletion {
            link,
            session,
            result,
        } = completion;
        let active = {
            let state = link.state.borrow();
            !state.closed && state.tab.is_some()
        };
        if !active {
            if let Some(game) = result.ok().map(|started| started.game) {
                let stopped = link.runtime.close_game(game);
                self.active.remember_closing(stopped);
            }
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
        if self.tabs.active() == Some(link.tab_id) && self.pages.page() == super::super::Page::Board
        {
            link.reload_view(cx);
        }
        if let Some(game) = close_game {
            let stopped = link.runtime.close_game(game);
            self.active.remember_closing(stopped);
        }
        if let Some(events) = events {
            PlayActivity::finish_events(link.clone(), session, events, cx);
        }
        if accepted {
            self.after_play_changed(cx);
        }
    }

    pub(super) fn apply_play_background(
        &mut self,
        background: PlayBackground,
        cx: &mut Context<Self>,
    ) -> bool {
        let PlayBackground {
            link,
            session,
            event,
        } = background;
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
        if self.tabs.active() == Some(link.tab_id) && self.pages.page() == super::super::Page::Board
        {
            link.reload_view(cx);
        }
        self.after_play_changed(cx);
        true
    }
}
