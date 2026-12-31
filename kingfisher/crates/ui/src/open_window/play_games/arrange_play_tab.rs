//! Opening, selecting and handing over play activity tabs.

use gpui::Context;
use kingfisher_app::arrange_tabs::{ActivityKind, TabContent, TabId};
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

    fn create_activity(&mut self, tab_id: TabId, kind: ActivityKind, cx: &mut Context<Self>) {
        if self.activities.contains_key(&tab_id) {
            return;
        }
        match kind {
            ActivityKind::PlayEngine => {
                let activity = PlayActivity::open(tab_id, self, None, cx);
                self.activities.insert(tab_id, Box::new(activity));
            }
            ActivityKind::SolvePuzzles => self.create_puzzle_activity(tab_id, cx),
        }
    }

    fn create_play_activity(&mut self, tab_id: TabId, fen: Option<String>, cx: &mut Context<Self>) {
        if self.activities.contains_key(&tab_id) {
            return;
        }
        let activity = PlayActivity::open(tab_id, self, fen, cx);
        self.activities.insert(tab_id, Box::new(activity));
    }

    pub(in crate::open_window) fn ensure_activity(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) {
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

    fn active_start_tab(&self) -> Option<TabId> {
        self.tabs.active().filter(|id| {
            self.tabs
                .tab(*id)
                .is_some_and(|tab| matches!(tab.content(), TabContent::Start))
        })
    }

    fn reveal_play_activity(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.tabs.active() != Some(tab_id) {
            drop(self.tabs.activate(tab_id));
        }
        if self.pages.page() != super::super::Page::Board {
            self.finish_active_comment(cx);
            self.pages.show(super::super::Page::Board);
        }
        self.ensure_activity(tab_id, cx);
        self.sync_tabs(cx);
        self.refresh_active_view(cx);
        self.schedule_session(cx);
        self.focus_active(cx);
        cx.notify();
    }

    pub(in crate::open_window) fn open_play_engine(&mut self, cx: &mut Context<Self>) {
        let (tab_id, fen) = match self.active_start_tab() {
            Some(id) => {
                drop(
                    self.tabs
                        .replace_content(id, TabContent::Activity(ActivityKind::PlayEngine)),
                );
                (id, None)
            }
            None => (
                self.tabs
                    .open_new(TabContent::Activity(ActivityKind::PlayEngine)),
                None,
            ),
        };
        self.create_play_activity(tab_id, fen, cx);
        self.reveal_play_activity(tab_id, cx);
    }

    pub(in crate::open_window) fn show_play_engine(&mut self, cx: &mut Context<Self>) {
        let active_play = self.tabs.active().filter(|id| self.is_play_tab(*id));
        if let Some(id) = active_play {
            self.reveal_play_activity(id, cx);
            return;
        }
        let idle = self.tabs.tabs().iter().find_map(|tab| {
            let TabContent::Activity(ActivityKind::PlayEngine) = tab.content() else {
                return None;
            };
            self.activities
                .get(&tab.id())
                .is_some_and(|activity| activity.is_idle(cx))
                .then_some(tab.id())
        });
        if let Some(id) = idle {
            self.reveal_play_activity(id, cx);
            return;
        }
        self.open_play_engine(cx);
    }

    pub(in crate::open_window) fn play_from_here(&mut self, fen: String, cx: &mut Context<Self>) {
        let tab_id = match self.active_start_tab() {
            Some(id) => {
                drop(
                    self.tabs
                        .replace_content(id, TabContent::Activity(ActivityKind::PlayEngine)),
                );
                id
            }
            None => self
                .tabs
                .open_new(TabContent::Activity(ActivityKind::PlayEngine)),
        };
        self.create_play_activity(tab_id, Some(fen), cx);
        self.reveal_play_activity(tab_id, cx);
    }

    fn is_play_tab(&self, tab_id: TabId) -> bool {
        self.tabs.tab(tab_id).is_some_and(|tab| {
            matches!(
                tab.content(),
                TabContent::Activity(ActivityKind::PlayEngine)
            )
        })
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
