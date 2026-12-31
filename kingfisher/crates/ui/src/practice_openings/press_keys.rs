//! Keyboard commands of the opening practice view.

use gpui::{App, Context, KeyDownEvent, Window};

use super::build_commands::CommandId;
use super::{PracticeOpeningsEvent, PracticeOpeningsView};

fn command_for_event(event: &KeyDownEvent) -> Option<CommandId> {
    if event.keystroke.modifiers.modified() {
        return None;
    }
    match event.keystroke.key.as_str() {
        "p" => Some(CommandId::Practice),
        "h" => Some(CommandId::RevealHint),
        "s" => Some(CommandId::ShowAnswer),
        "n" => Some(CommandId::Next),
        "escape" => Some(CommandId::BackToOverview),
        _ => None,
    }
}

impl PracticeOpeningsView {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The letters belong to a move that is being typed.
        if self.board.read(cx).is_entering() {
            return;
        }
        let Some(id) = command_for_event(event) else {
            return;
        };
        if !self.command_enabled(id, cx) {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.execute_command(id, cx);
    }

    pub(super) fn emit_event(&self, event: PracticeOpeningsEvent, cx: &mut App) {
        (self.event_handler)(event, cx);
    }
}
