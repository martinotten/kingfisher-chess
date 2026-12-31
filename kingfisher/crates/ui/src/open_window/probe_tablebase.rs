//! Asking the endgame tablebase about positions with few pieces.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::probe_tablebase::{TablebaseData, TablebaseError, is_covered};
use shakmaty::Chess;

use super::Workspace;
use super::request_online::{ASK_DELAY, Question, wait_for};
use crate::probe_tablebase::TablebaseEvent;

pub(super) type TablebaseQuestion = Question<Chess, TablebaseData, TablebaseError>;

impl Workspace {
    /// The visible position when the tablebase knows it and may be asked.
    fn tablebase_position(&self) -> Option<Chess> {
        if !self.services.engines.permission.enabled() {
            return None;
        }
        self.explorer_position().filter(is_covered)
    }

    pub(super) fn refresh_tablebase(&mut self, cx: &mut Context<Self>) {
        let Some(position) = self.tablebase_position() else {
            self.explorer.tablebase.stop();
            self.update_explorer_panel(cx, |panel, cx| panel.show_tablebase(None, cx));
            return;
        };
        if self.explorer.tablebase.is_open(&position) {
            self.ask_tablebase(position, cx);
        }
        let state = self.explorer.tablebase.state();
        self.update_explorer_panel(cx, |panel, cx| panel.show_tablebase(Some(state), cx));
    }

    fn ask_tablebase(&mut self, position: Chess, cx: &mut Context<Self>) {
        let (number, cancel) = self.explorer.tablebase.begin(position.clone());
        let tablebase = Arc::clone(&self.services.online.tablebase);
        let answer = async move { tablebase.probe(&position, &cancel).await };
        let take = move |workspace: &mut Self, result, cx: &mut Context<Self>| {
            if workspace.explorer.tablebase.finish(number, result) {
                workspace.refresh_tablebase(cx);
            }
        };
        let asking = wait_for(ASK_DELAY, answer, take, cx);
        self.explorer.tablebase.wait_with(asking);
    }

    pub(super) fn on_tablebase_event(
        &mut self,
        tab_id: TabId,
        event: TablebaseEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TablebaseEvent::PlayMove(mv) => self.play_explorer_move(tab_id, mv, cx),
            TablebaseEvent::Retry => {
                self.explorer.tablebase.stop();
                self.refresh_tablebase(cx);
            }
        }
    }
}
