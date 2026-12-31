//! Board sizing from the view's own bounds and its board state.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Bounds, Context, Entity, IntoElement, Pixels, WeakEntity, canvas, prelude::*};
use kingfisher_app::practice_openings::{Hint, PracticeScreen};
use shakmaty::Color;

use super::{BoardState, EnterMoveView, PracticeOpeningsView};
use crate::draw_board::{BoardDisplay, Circle, Orientation, ShapeColor};

const STACK_BREAKPOINT: f32 = 700.0;
const PANEL_MIN_WIDTH: f32 = 280.0;

impl PracticeOpeningsView {
    pub(super) fn sync_board(&mut self, cx: &mut Context<Self>) {
        let state = self.state.as_ref();
        let training = state.and_then(|state| match &state.screen {
            PracticeScreen::Training(training) => Some((state, training)),
            PracticeScreen::Overview | PracticeScreen::Loading(_) | PracticeScreen::Result(_) => {
                None
            }
        });
        let card = training.and_then(|(_, training)| training.card.as_ref());
        let position = card.map_or_else(shakmaty::Chess::default, |card| card.position.clone());
        let last_move = card.and_then(|card| card.last_move);
        let orientation = match state.map_or(Color::White, |state| state.color) {
            Color::White => Orientation::WhiteBottom,
            Color::Black => Orientation::BlackBottom,
        };
        let read_only = training.is_none_or(|(_, training)| training.feedback.is_some());
        let circles = training
            .and_then(|(_, training)| training.hint.as_ref())
            .map_or_else(Vec::new, hint_circles);
        let board_state = BoardState {
            position,
            last_move,
            orientation,
            side: self.board_side,
            coordinates: BoardDisplay::current(cx).coordinates,
            premove_allowed: false,
            circles,
            arrows: Vec::new(),
            read_only,
        };
        self.board
            .update(cx, |board, cx| board.set_state(board_state, cx));
    }

    pub(super) fn stage_board(&mut self, cx: &mut Context<Self>) {
        let Some(own) = *self.bounds.borrow() else {
            return;
        };
        let width = f32::from(own.size.width);
        let height = f32::from(own.size.height);
        let outer = 32.0;
        let side = if width < STACK_BREAKPOINT {
            let by_width = (width - outer).max(160.0);
            let by_height = (height * 0.45).max(160.0);
            by_width.min(by_height)
        } else {
            let by_width = (width - PANEL_MIN_WIDTH - outer - 16.0).max(160.0);
            let by_height = (height - outer).max(160.0);
            by_width.min(by_height)
        };
        if self.board_side != side {
            self.board_side = side;
            self.sync_board(cx);
        }
    }

    pub(super) fn view_width(&self) -> f32 {
        self.bounds
            .borrow()
            .map_or(0.0, |bounds| f32::from(bounds.size.width))
    }

    pub(super) fn board_element(&self) -> Entity<EnterMoveView> {
        self.board.clone()
    }

    pub(super) fn bounds_probe(&self, weak: WeakEntity<PracticeOpeningsView>) -> impl IntoElement {
        let slot = Rc::clone(&self.bounds);
        canvas(
            move |bounds, window, cx| {
                if !update_bounds(&slot, bounds) {
                    return;
                }
                window.defer(cx, move |_window, cx| {
                    drop(weak.update(cx, |_, cx| cx.notify()));
                });
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

pub(super) fn update_bounds(
    slot: &Rc<RefCell<Option<Bounds<Pixels>>>>,
    bounds: Bounds<Pixels>,
) -> bool {
    let mut guard = slot.borrow_mut();
    let current = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let previous = guard.map(|old| (f32::from(old.size.width), f32::from(old.size.height)));
    *guard = Some(bounds);
    previous != Some(current)
}

fn hint_circles(hint: &Hint) -> Vec<Circle> {
    match hint {
        Hint::Squares { from, to } => from
            .iter()
            .chain(to.iter())
            .map(|square| Circle::new(*square, ShapeColor::Yellow))
            .collect(),
        Hint::Piece { .. } | Hint::Answer { .. } => Vec::new(),
    }
}
