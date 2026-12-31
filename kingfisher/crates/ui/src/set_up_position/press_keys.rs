//! Keyboard control of the setup board, palette and cancel handling.

use gpui::{Context, KeyDownEvent, Window};
use kingfisher_app::set_up_position::SetupAction;
use shakmaty::{Piece, Square};

use super::SetupPositionView;
use super::translate_setup::PALETTE;

#[derive(Clone, Copy)]
enum CursorDirection {
    Left,
    Right,
    Up,
    Down,
}

fn plain_key(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    !modifiers.control && !modifiers.platform && !modifiers.alt && !modifiers.function
}

fn direction(key: &str) -> Option<CursorDirection> {
    match key {
        "left" => Some(CursorDirection::Left),
        "right" => Some(CursorDirection::Right),
        "up" => Some(CursorDirection::Up),
        "down" => Some(CursorDirection::Down),
        _ => None,
    }
}

fn step_square(square: Square, direction: CursorDirection, flipped: bool) -> Square {
    let raw = u8::from(square);
    let file = i16::from(raw % 8);
    let rank = i16::from(raw / 8);
    let (mut df, mut dr) = match direction {
        CursorDirection::Left => (-1, 0),
        CursorDirection::Right => (1, 0),
        CursorDirection::Up => (0, 1),
        CursorDirection::Down => (0, -1),
    };
    if flipped {
        df = -df;
        dr = -dr;
    }
    let next_file = (file + df).clamp(0, 7) as u8;
    let next_rank = (rank + dr).clamp(0, 7) as u8;
    Square::try_from(next_rank * 8 + next_file).unwrap_or(square)
}

impl SetupPositionView {
    pub(super) fn on_board_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !plain_key(event) {
            return;
        }
        let key = event.keystroke.key.as_str();
        let flipped = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.flipped);
        if let Some(direction) = direction(key) {
            self.cursor = step_square(self.cursor, direction, flipped);
            self.capture_key(window, cx);
            return;
        }
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        match key {
            "enter" | "space" => {
                let action = match snapshot.brush {
                    Some(piece) => SetupAction::PlacePiece {
                        square: self.cursor,
                        piece,
                    },
                    None => SetupAction::RemovePiece(self.cursor),
                };
                self.dispatch(&action, cx);
                self.capture_key(window, cx);
            }
            "delete" | "backspace" => {
                self.dispatch(&SetupAction::RemovePiece(self.cursor), cx);
                self.capture_key(window, cx);
            }
            _ => {}
        }
    }

    pub(super) fn on_palette_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !plain_key(event) {
            return;
        }
        let len = PALETTE.len();
        let key = event.keystroke.key.as_str();
        let next = match key {
            "left" | "up" => Some((self.palette_index + len - 1) % len),
            "right" | "down" => Some((self.palette_index + 1) % len),
            "home" => Some(0),
            "end" => Some(len - 1),
            "enter" | "space" => Some(self.palette_index),
            _ => None,
        };
        let Some(index) = next else {
            return;
        };
        self.palette_index = index;
        let brush: Option<Piece> = PALETTE.get(index).copied().flatten();
        self.dispatch(&SetupAction::SelectBrush(brush), cx);
        self.capture_key(window, cx);
    }

    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .opening
            .update(cx, |opening, cx| opening.handle_key(event, window, cx))
        {
            cx.notify();
            return;
        }
        if event.keystroke.key.as_str() != "escape" {
            return;
        }
        if self.ep_open {
            self.ep_open = false;
            self.capture_key(window, cx);
            return;
        }
        if self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.confirm_apply)
        {
            self.decide(&SetupAction::DismissConfirm, window, cx);
        } else {
            self.dispatch(&SetupAction::Cancel, cx);
        }
        self.capture_key(window, cx);
    }

    fn capture_key(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}
