//! Keyboard commands of the review view.

use gpui::{App, Context, KeyDownEvent, Window};

use super::build_commands::CommandId;
use super::{ReviewGameEvent, ReviewGameView};

fn command_for_event(event: &KeyDownEvent) -> Option<CommandId> {
    let key = event.keystroke.key.as_str();
    if key.eq_ignore_ascii_case("f12") && !event.keystroke.modifiers.modified() {
        return Some(CommandId::Start);
    }
    if key == "escape" && !event.keystroke.modifiers.modified() {
        return Some(CommandId::Cancel);
    }
    None
}

impl ReviewGameView {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = command_for_event(event) else {
            return;
        };
        if self.command_enabled(id, cx) {
            cx.stop_propagation();
            self.execute_command(id, cx);
        }
    }

    pub(super) fn emit_event(&self, event: ReviewGameEvent, cx: &mut App) {
        (self.event_handler)(event, cx);
    }
}
