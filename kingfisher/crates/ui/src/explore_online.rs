//! What was played online in the position on the board, with a filter and notable games.

mod edit_filter;
mod render_filter;
mod render_games;
mod render_online;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, FocusHandle, Focusable};
use kingfisher_app::explore_online::{
    OnlineFilter, OnlinePosition, OnlineSource, OnlineState, PositionMove,
};
use shakmaty::Move;

use self::edit_filter::FilterFields;
pub(crate) use self::translate_errors::explorer_problem;
use crate::list_played_moves::{PlayedMove, PlayedMoves, PlayedMovesView};

/// What the user decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExploreOnlineEvent {
    /// Play a move from the list.
    PlayMove(Move),
    /// Open a listed game.
    OpenGame {
        /// Where the game comes from.
        source: OnlineSource,
        /// Its name on the server.
        id: String,
    },
    /// Count other games.
    ChangeFilter(OnlineFilter),
    /// Go where the user can sign in.
    SignIn,
    /// Ask again after a failure.
    Retry,
}

type EventHandler = Rc<dyn Fn(ExploreOnlineEvent, &mut App)>;

/// The online part of the explorer panel.
pub struct ExploreOnlineView {
    state: Arc<OnlineState>,
    source: OnlineSource,
    filter: OnlineFilter,
    filter_open: bool,
    fields: FilterFields,
    moves: Entity<PlayedMovesView>,
    games_focus: FocusHandle,
    active_game: usize,
    handler: EventHandler,
}

impl ExploreOnlineView {
    /// Creates the view with the remembered filter; `handler` receives what the user decides.
    pub fn new(
        filter: OnlineFilter,
        handler: impl Fn(ExploreOnlineEvent, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let handler: EventHandler = Rc::new(handler);
        let play = Rc::clone(&handler);
        let choose = move |mv, cx: &mut App| play(ExploreOnlineEvent::PlayMove(mv), cx);
        Self {
            state: Arc::new(OnlineState::new()),
            source: OnlineSource::Masters,
            fields: FilterFields::new(&filter, cx),
            filter,
            filter_open: false,
            moves: cx.new(|cx| PlayedMovesView::new(choose, cx)),
            games_focus: cx.focus_handle().tab_stop(true),
            active_game: 0,
            handler,
        }
    }

    /// Shows which games are asked for and what is known about them.
    pub fn show(&mut self, source: OnlineSource, state: Arc<OnlineState>, cx: &mut Context<Self>) {
        let content = state.visible_answer().map(played_moves).unwrap_or_default();
        self.moves
            .update(cx, |view, cx| view.show(content, state.is_stale(), cx));
        if state.answer() != self.state.answer() {
            self.active_game = 0;
        }
        self.source = source;
        self.state = state;
        cx.notify();
    }

    fn emit(&self, event: ExploreOnlineEvent, cx: &mut App) {
        (self.handler)(event, cx);
    }
}

impl Focusable for ExploreOnlineView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.moves.read(cx).focus_handle(cx)
    }
}

fn played_moves(position: &OnlinePosition) -> PlayedMoves {
    let convert = |item: &PositionMove| PlayedMove {
        chess_move: item.chess_move,
        san: item.san.clone(),
        games: item
            .white
            .saturating_add(item.draws)
            .saturating_add(item.black),
        white: item.white,
        draws: item.draws,
        black: item.black,
        average_rating: item.average_rating.map(f64::from),
    };
    PlayedMoves {
        total: position.total(),
        last_year: None,
        moves: position.moves.iter().map(convert).collect(),
    }
}
