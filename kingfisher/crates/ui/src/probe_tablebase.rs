//! What the endgame tablebase says about the position on the board.

mod render_tablebase;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Context, FocusHandle, KeyDownEvent, ScrollHandle, Window};
use kingfisher_app::probe_tablebase::{TablebaseMove, TablebaseState};
use shakmaty::Move;

use crate::navigate_rows::target_row;

/// What the user decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TablebaseEvent {
    /// Play a move from the list.
    PlayMove(Move),
    /// Ask again after a failure.
    Retry,
}

type EventHandler = Rc<dyn Fn(TablebaseEvent, &mut App)>;

/// The verdict of the tablebase and all legal moves, the best first.
pub struct TablebaseView {
    state: Arc<TablebaseState>,
    active: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    handler: EventHandler,
}

impl TablebaseView {
    /// Creates the view; `handler` receives what the user decides.
    pub fn new(
        handler: impl Fn(TablebaseEvent, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            state: Arc::new(TablebaseState::new()),
            active: 0,
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            handler: Rc::new(handler),
        }
    }

    /// Shows what is known about the position.
    pub fn show(&mut self, state: Arc<TablebaseState>, cx: &mut Context<Self>) {
        if state.request() != self.state.request() {
            self.active = 0;
        }
        self.state = state;
        cx.notify();
    }

    /// The moves of the shown position; those of an earlier one cannot be played any more.
    fn moves(&self) -> &[TablebaseMove] {
        self.state.answer().map_or(&[], |answer| &answer.moves)
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "enter" {
            self.play(self.active, cx);
        } else if let Some(row) = target_row(key, Some(self.active), self.moves().len()) {
            self.active = row;
            self.scroll.scroll_to_item(row);
            cx.notify();
        }
    }

    fn play(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active = index;
        cx.notify();
        if let Some(item) = self.moves().get(index) {
            let event = TablebaseEvent::PlayMove(item.chess_move);
            (self.handler)(event, cx);
        }
    }
}
