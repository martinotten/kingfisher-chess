//! Keyboard commands of the opening practice view.

use gpui::{App, Context, KeyDownEvent, Window};

use super::{PracticeOpeningsEvent, PracticeOpeningsView};
use crate::assign_keys::pressed_command;
use crate::translate_text::Language;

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
        let commands = self.commands(Language::current(cx));
        let commands = commands.iter().map(|entry| (entry.id, entry.key));
        let Some(id) = pressed_command(commands, &event.keystroke, cx) else {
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
