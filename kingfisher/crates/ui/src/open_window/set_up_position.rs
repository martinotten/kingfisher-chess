//! Setting up a position inside the tab that will show it.
//!
//! The editor covers the start page or the game of its tab. Nothing in the tab
//! changes before the position is applied.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin, Orientation};
use kingfisher_app::set_up_position::{AppliedSetup, SetupPositionFlow};
use kingfisher_domain::game_tree::GameTree;

use super::Workspace;
use super::start_workspace::defer_update;
use crate::set_up_position::{SetupAccess, SetupEvent, SetupPositionView, SetupUpdate};

impl Workspace {
    /// Covers the start page with the editor for a new game.
    pub(super) fn set_up_new_game(&mut self, cx: &mut Context<Self>) {
        if let Some(tab_id) = self.active_start_tab() {
            self.show_setup(tab_id, SetupPositionFlow::new_game(), cx);
        }
    }

    /// Covers a game with the editor, starting from the position it shows.
    pub(super) fn set_up_in_game(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            return;
        };
        let has_moves = game.tree().main_line().nth(1).is_some();
        let flipped = game.orientation() == Orientation::Black;
        let flow = SetupPositionFlow::edit_game(game.position(), has_moves, flipped);
        self.stop_current_analysis();
        self.show_setup(tab_id, flow, cx);
    }

    fn show_setup(&mut self, tab_id: TabId, flow: SetupPositionFlow, cx: &mut Context<Self>) {
        let access = connect_setup(flow);
        let view = cx.new(|cx| SetupPositionView::new(access, cx));
        let weak = cx.weak_entity();
        view.update(cx, |view, _| {
            view.set_event_handler(move |event, cx| {
                defer_setup_event(weak.clone(), (tab_id, event), cx);
            });
        });
        self.setups.insert(tab_id, view);
        self.focus_active(cx);
        cx.notify();
    }

    fn finish_setup(&mut self, tab_id: TabId, event: SetupEvent, cx: &mut Context<Self>) {
        if self.setups.remove(&tab_id).is_none() {
            return;
        }
        if let SetupEvent::Apply(setup) = event {
            self.apply_setup(tab_id, setup, cx);
        }
        self.refresh_active_view(cx);
        self.reload_active_game_view(cx);
        self.focus_active(cx);
        self.after_tabs_changed(cx);
    }

    fn apply_setup(&mut self, tab_id: TabId, setup: AppliedSetup, cx: &mut Context<Self>) {
        let AppliedSetup { start, flipped } = setup;
        let orientation = if flipped {
            Orientation::Black
        } else {
            Orientation::White
        };
        let changed = self.apply_game_update(
            tab_id,
            &mut |game| {
                // The editor hands over legal positions only.
                drop(game.replace_start(start.clone()));
                game.set_orientation(orientation);
            },
            cx,
        );
        if changed.is_none() {
            let mut game = EditedGame::from_restored(GameTree::new(start), GameOrigin::New, true);
            game.set_orientation(orientation);
            drop(self.tabs.replace_content(tab_id, TabContent::game(game)));
        }
    }

    /// The editor covering the active tab.
    pub(super) fn active_setup(&self) -> Option<&Entity<SetupPositionView>> {
        self.setups.get(&self.tabs.active()?)
    }

    /// Forgets editors whose tab closed or shows something else now.
    pub(super) fn drop_orphaned_setups(&mut self) {
        let tabs = &self.tabs;
        self.setups.retain(|id, _| {
            tabs.tab(*id)
                .is_some_and(|tab| matches!(tab.content(), TabContent::Start | TabContent::Game(_)))
        });
    }
}

fn defer_setup_event(weak: WeakEntity<Workspace>, sent: (TabId, SetupEvent), cx: &mut App) {
    let (tab_id, event) = sent;
    defer_update(cx, weak, move |workspace, cx| {
        workspace.finish_setup(tab_id, event, cx);
    });
}

fn connect_setup(flow: SetupPositionFlow) -> SetupAccess {
    let flow = Rc::new(RefCell::new(flow));
    let shown = Rc::clone(&flow);
    SetupAccess::new(
        move |_| Some(shown.borrow().snapshot()),
        move |_, action| {
            let mut flow = flow.borrow_mut();
            let effects = flow.apply(action.clone());
            Some(SetupUpdate {
                snapshot: flow.snapshot(),
                effects,
            })
        },
    )
}
