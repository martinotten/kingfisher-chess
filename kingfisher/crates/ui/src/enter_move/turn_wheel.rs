//! Going through the moves of a game with the wheel over its board.

use gpui::{Context, ScrollDelta, ScrollEvent, Window};

use super::render_enter_move::EnterMoveView;
use super::store_entry::MoveEntry;

/// How far a touchpad has to be moved for one move.
const PIXELS_PER_MOVE: f32 = 40.0;

/// Where the wheel leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelStep {
    /// To the move before.
    Back,
    /// To the next move.
    Forward,
}

/// Collects small movements of a touchpad until they are worth one move.
#[derive(Default)]
pub(super) struct WheelTravel(f32);

impl WheelTravel {
    /// The step after the wheel moved by `delta`. A wheel makes one step for each notch.
    pub(super) fn step(&mut self, delta: ScrollDelta) -> Option<WheelStep> {
        let travelled = match delta {
            ScrollDelta::Lines(lines) => {
                self.0 = 0.0;
                lines.y * PIXELS_PER_MOVE
            }
            ScrollDelta::Pixels(pixels) => {
                let more = f32::from(pixels.y);
                // Turning round starts again.
                if self.0 * more < 0.0 {
                    self.0 = 0.0;
                }
                self.0 + more
            }
        };
        if matches!(delta, ScrollDelta::Pixels(_)) && travelled.abs() < PIXELS_PER_MOVE {
            self.0 = travelled;
            return None;
        }
        self.0 = 0.0;
        if travelled > 0.0 {
            Some(WheelStep::Back)
        } else if travelled < 0.0 {
            Some(WheelStep::Forward)
        } else {
            None
        }
    }
}

impl EnterMoveView {
    pub(super) fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(handler) = self.on_wheel.clone() else {
            return;
        };
        if !MoveEntry::current(cx).wheel {
            return;
        }
        cx.stop_propagation();
        if let Some(step) = self.wheel.step(event.delta) {
            handler(step, window, cx);
        }
    }
}
