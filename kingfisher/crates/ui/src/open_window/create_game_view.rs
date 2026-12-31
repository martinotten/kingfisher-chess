//! Creating the editor view of the active game tab with its side panels.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, AppContext as _, Context};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::EditedGame;

use super::Workspace;
use super::navigate_window::defer_edit_event;
use crate::edit_game::{EditGameView, GameAccess, GamePanel, GameSnapshot};

impl Workspace {
    pub(super) fn create_game_view(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let slot = Rc::new(RefCell::new(self.game_snapshot(tab_id)));
        self.active.slot = Some(Rc::clone(&slot));
        let read_slot = Rc::clone(&slot);
        let read = move |_: &App| read_slot.borrow().clone();
        let update_slot = Rc::clone(&slot);
        let update_weak = weak.clone();
        let update = move |cx: &mut App, change: &mut dyn FnMut(&mut EditedGame)| {
            let result = update_weak
                .update(cx, |workspace, cx| {
                    workspace.apply_game_update(tab_id, change, cx)
                })
                .ok()
                .flatten();
            if let Some(snapshot) = &result {
                *update_slot.borrow_mut() = Some(snapshot.clone());
            }
            result
        };
        let access = GameAccess::new(read, update);
        let event_weak = weak;
        let view = cx.new(|cx| {
            let mut view = EditGameView::new(access, cx);
            view.set_event_handler(move |event, cx| {
                defer_edit_event(event_weak.clone(), tab_id, event, cx);
            });
            view
        });
        let explorer = self.ensure_explorer_panel(tab_id, cx);
        let report = self.ensure_review(tab_id, cx);
        let panel = self
            .panels
            .get(&tab_id)
            .copied()
            .unwrap_or(GamePanel::Moves);
        let hidden = self.moves_hidden;
        view.update(cx, |view, cx| {
            view.set_explorer_panel(explorer.into(), cx);
            view.set_report_panel(report.into(), cx);
            view.show_panel(panel, cx);
            view.hide_moves(hidden, cx);
        });
        self.active.view = Some((tab_id, view));
    }

    fn game_snapshot(&self, tab_id: TabId) -> Option<GameSnapshot> {
        self.tabs
            .tab(tab_id)?
            .content()
            .as_game()
            .map(GameSnapshot::capture)
    }
}
