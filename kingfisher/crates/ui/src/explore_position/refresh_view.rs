use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity};
use kingfisher_app::explore_position::{ExplorePositionState, MoveStats, PositionStats};

use super::{ExploreAccess, ExplorePositionEvent, ExplorePositionView, UPDATE_DELAY};
use crate::list_played_moves::{PlayedMove, PlayedMoves, PlayedMovesView};

impl ExplorePositionView {
    /// Creates the view from its tab access.
    pub fn new(access: ExploreAccess, cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let moves = cx.new(|cx| {
            let choose = move |mv, cx: &mut App| {
                let event = ExplorePositionEvent::PlayMove(mv);
                drop(weak.update(cx, |view, cx| view.emit(event, cx)));
            };
            PlayedMovesView::new(choose, cx)
        });
        let displayed = access.read(cx);
        if let Some(state) = &displayed {
            show_moves(&moves, state, cx);
        }
        Self {
            access,
            displayed,
            pending: None,
            cooldown: false,
            cooldown_task: None,
            moves,
            handler: None,
        }
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(
        &mut self,
        handler: impl Fn(ExplorePositionEvent, &mut App) + 'static,
    ) {
        self.handler = Some(Rc::new(handler));
    }

    /// Reads the state again and updates at most once per [`UPDATE_DELAY`].
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(next) => self.receive(next, cx),
            None => self.clear(cx),
        }
    }

    fn receive(&mut self, next: Arc<ExplorePositionState>, cx: &mut Context<Self>) {
        if self.displayed.as_deref() == Some(next.as_ref()) {
            self.pending = None;
            return;
        }
        if self.cooldown {
            self.pending = Some(next);
            return;
        }
        self.show(next, cx);
    }

    fn show(&mut self, next: Arc<ExplorePositionState>, cx: &mut Context<Self>) {
        show_moves(&self.moves, &next, cx);
        self.displayed = Some(next);
        self.start_cooldown(cx);
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        if self.displayed.take().is_some() {
            cx.notify();
        }
    }

    fn start_cooldown(&mut self, cx: &mut Context<Self>) {
        self.cooldown = true;
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(UPDATE_DELAY).await;
            drop(weak.update(cx, |view, cx| view.finish_cooldown(cx)));
        });
        self.cooldown_task = Some(task);
        cx.notify();
    }

    fn finish_cooldown(&mut self, cx: &mut Context<Self>) {
        self.cooldown_task = None;
        self.cooldown = false;
        if let Some(next) = self.pending.take() {
            self.show(next, cx);
        }
    }

    pub(super) fn emit(&self, event: ExplorePositionEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }
}

fn show_moves(view: &Entity<PlayedMovesView>, state: &ExplorePositionState, cx: &mut App) {
    let content = state.visible_answer().map(played_moves).unwrap_or_default();
    view.update(cx, |view, cx| view.show(content, state.is_stale(), cx));
}

fn played_moves(stats: &PositionStats) -> PlayedMoves {
    let convert = |item: &MoveStats| PlayedMove {
        chess_move: item.chess_move,
        san: item.san.clone(),
        games: item.games,
        white: item.white_wins,
        draws: item.draws,
        black: item.black_wins,
        average_rating: item.average_rating,
    };
    PlayedMoves {
        total: stats.total,
        last_year: stats.moves.iter().filter_map(|item| item.last_year).max(),
        moves: stats.moves.iter().map(convert).collect(),
    }
}
