//! The moves played from the position on the board, how often, and how those games ended.

mod render_moves;
mod render_share;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{App, Context, FocusHandle, Focusable, KeyDownEvent, Window};
use shakmaty::Move;

use crate::navigate_rows::target_row;

/// One move played from the position.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlayedMove {
    /// The move, legal in the position.
    pub(crate) chess_move: Move,
    /// The move in SAN notation.
    pub(crate) san: String,
    /// Number of games, including those without a result.
    pub(crate) games: u64,
    /// Games won by White.
    pub(crate) white: u64,
    /// Drawn games.
    pub(crate) draws: u64,
    /// Games won by Black.
    pub(crate) black: u64,
    /// Average rating of the players, when known.
    pub(crate) average_rating: Option<f64>,
}

/// What was played from one position.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PlayedMoves {
    /// Number of games that reached the position.
    pub(crate) total: u64,
    /// Year of the newest of them, when known.
    pub(crate) last_year: Option<u16>,
    /// The moves, the most frequent first.
    pub(crate) moves: Vec<PlayedMove>,
}

type MoveHandler = Rc<dyn Fn(Move, &mut App)>;

/// The list of played moves; one is active for the keyboard.
pub(crate) struct PlayedMovesView {
    content: PlayedMoves,
    stale: bool,
    active: usize,
    focus: FocusHandle,
    handler: MoveHandler,
}

impl PlayedMovesView {
    /// Creates an empty list; `handler` receives the move the user chooses.
    pub(crate) fn new(handler: impl Fn(Move, &mut App) + 'static, cx: &mut Context<Self>) -> Self {
        Self {
            content: PlayedMoves::default(),
            stale: false,
            active: 0,
            focus: cx.focus_handle().tab_stop(true),
            handler: Rc::new(handler),
        }
    }

    /// Shows other moves. Stale ones belong to an earlier position and cannot be chosen.
    pub(crate) fn show(&mut self, content: PlayedMoves, stale: bool, cx: &mut Context<Self>) {
        self.active = self.active.min(content.moves.len().saturating_sub(1));
        self.content = content;
        self.stale = stale;
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "enter" {
            self.choose(self.active, cx);
        } else if let Some(row) = target_row(key, Some(self.active), self.content.moves.len()) {
            self.active = row;
            cx.notify();
        }
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active = index;
        cx.notify();
        let chosen = self.content.moves.get(index).filter(|_| !self.stale);
        if let Some(item) = chosen {
            (Rc::clone(&self.handler))(item.chess_move, cx);
        }
    }
}

impl Focusable for PlayedMovesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
