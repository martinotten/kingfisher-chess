//! Pointer editing on the setup board and in the piece palette.

use gpui::{
    App, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
    canvas, prelude::*,
};
use kingfisher_app::set_up_position::{SetupAction, SetupSnapshot};
use shakmaty::{Piece, Square};

use super::SetupPositionView;
use crate::draw_board::{BoardGeometry, Coordinates, GhostPiece, Orientation};

/// A mouse press on the setup board.
#[derive(Clone, Copy)]
pub(super) struct BoardPress<'a> {
    pub(super) button: MouseButton,
    pub(super) event: &'a MouseDownEvent,
}

/// A piece being dragged from the board or from the palette.
pub(super) struct DragState {
    pub(super) piece: Piece,
    pub(super) from: Option<Square>,
    pub(super) hover: Option<Square>,
    pub(super) local: Option<(f32, f32)>,
}

impl SetupPositionView {
    pub(super) fn board_orientation(flipped: bool) -> Orientation {
        if flipped {
            Orientation::BlackBottom
        } else {
            Orientation::WhiteBottom
        }
    }

    pub(super) fn board_geometry(&self, snapshot: &SetupSnapshot) -> BoardGeometry {
        let orientation = Self::board_orientation(snapshot.flipped);
        BoardGeometry::for_board(self.board_side, orientation, Coordinates::Inside)
    }

    fn local_board_point(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = (*self.board_bounds.borrow())?;
        Some((
            f32::from(position.x - bounds.origin.x),
            f32::from(position.y - bounds.origin.y),
        ))
    }

    pub(super) fn board_square_at(
        &self,
        snapshot: &SetupSnapshot,
        position: Point<Pixels>,
    ) -> Option<Square> {
        let (x, y) = self.local_board_point(position)?;
        self.board_geometry(snapshot).point_to_square(x, y)
    }

    pub(super) fn on_board_mouse_down(
        &mut self,
        press: BoardPress<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let BoardPress { button, event } = press;
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let Some(square) = self.board_square_at(&snapshot, event.position) else {
            return;
        };
        window.focus(&self.board_focus, cx);
        if button == MouseButton::Right {
            self.dispatch(&SetupAction::RemovePiece(square), cx);
            return;
        }
        if let Some(piece) = snapshot.position.piece_at(square) {
            self.drag = Some(DragState {
                piece,
                from: Some(square),
                hover: Some(square),
                local: self.local_board_point(event.position),
            });
            cx.notify();
        } else if let Some(piece) = snapshot.brush {
            self.dispatch(&SetupAction::PlacePiece { square, piece }, cx);
        }
    }

    pub(super) fn on_palette_piece_down(
        &mut self,
        piece: Option<Piece>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.palette_focus, cx);
        self.dispatch(&SetupAction::SelectBrush(piece), cx);
        if let Some(piece) = piece {
            self.drag = Some(DragState {
                piece,
                from: None,
                hover: None,
                local: None,
            });
            cx.notify();
        }
    }

    pub(super) fn global_mouse_move(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        if self.drag.is_none() {
            return;
        }
        let local = self.local_board_point(position);
        let hover = self.board_square_at(&snapshot, position);
        if let Some(drag) = self.drag.as_mut() {
            drag.local = local;
            drag.hover = hover;
        }
        cx.notify();
    }

    pub(super) fn finish_pointer_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let target = self.board_square_at(&snapshot, position);
        match drag.from {
            Some(from) if target == Some(from) => self.click_piece_square(from, &snapshot, cx),
            Some(from) => {
                let action = SetupAction::MovePiece { from, to: target };
                self.dispatch(&action, cx);
            }
            None => {
                if let Some(square) = target {
                    let action = SetupAction::PlacePiece {
                        square,
                        piece: drag.piece,
                    };
                    self.dispatch(&action, cx);
                }
            }
        }
        cx.notify();
    }

    fn click_piece_square(
        &mut self,
        square: Square,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) {
        let action = match snapshot.brush {
            Some(piece) => SetupAction::PlacePiece { square, piece },
            None => SetupAction::RemovePiece(square),
        };
        self.dispatch(&action, cx);
    }

    pub(super) fn ghost_piece(&self, snapshot: &SetupSnapshot) -> Option<GhostPiece> {
        let drag = self.drag.as_ref()?;
        let target = drag.hover?;
        let geometry = self.board_geometry(snapshot);
        let rect = geometry.square_rect(target)?;
        let (x, y) = drag
            .local
            .unwrap_or((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0));
        Some(GhostPiece::new(target, drag.piece).offset(
            x - rect.x - rect.width / 2.0,
            y - rect.y - rect.height / 2.0,
        ))
    }

    pub(super) fn global_pointer_listener(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let move_weak = weak.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    forward_move(&move_weak, event.position, cx);
                });
                window.on_mouse_event(move |event: &MouseUpEvent, _, _, cx| {
                    forward_up(&weak, event.position, cx);
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

fn forward_move(weak: &gpui::WeakEntity<SetupPositionView>, position: Point<Pixels>, cx: &mut App) {
    let Some(entity) = weak.upgrade() else {
        return;
    };
    entity.update(cx, |view, cx| view.global_mouse_move(position, cx));
}

fn forward_up(weak: &gpui::WeakEntity<SetupPositionView>, position: Point<Pixels>, cx: &mut App) {
    let Some(entity) = weak.upgrade() else {
        return;
    };
    entity.update(cx, |view, cx| view.finish_pointer_drag(position, cx));
}
