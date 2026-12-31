//! Letting pieces slide when a board shows another position.

use gpui::{Context, Task};
use shakmaty::{Chess, Position, Square};

use super::render_enter_move::EnterMoveView;
use crate::draw_board::{BoardDisplay, Slides, find_slides};

/// The pieces under way on one board.
#[derive(Default)]
pub(super) struct Sliding {
    pub(super) slides: Option<Slides>,
    /// Where a dragged piece was let go. It is there already.
    pub(super) dropped: Option<Square>,
    changes: usize,
    end: Option<Task<()>>,
}

impl EnterMoveView {
    /// Starts the way of the pieces to `next`, before the board shows it.
    pub(super) fn slide_to(&mut self, next: &Chess, cx: &mut Context<Self>) {
        let shown = self.machine.position();
        if shown == next {
            return;
        }
        let dropped = self.sliding.dropped.take();
        let mut pieces = find_slides(shown.board(), next.board());
        pieces.retain(|slide| Some(slide.to) != dropped);
        let duration = BoardDisplay::current(cx).slide.duration();
        let Some(duration) = duration.filter(|_| !pieces.is_empty()) else {
            self.sliding.slides = None;
            return;
        };
        self.sliding.changes += 1;
        self.sliding.slides = Some(Slides::new(pieces, duration, self.sliding.changes));
        // A board that is hidden and shown again must not repeat the last move.
        let timer = cx.background_executor().timer(duration);
        self.sliding.end = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let end = |view: &mut Self, cx: &mut Context<Self>| {
                view.sliding.slides = None;
                cx.notify();
            };
            drop(view.update(cx, end));
        }));
    }
}
