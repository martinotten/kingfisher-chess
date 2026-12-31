//! Keys of the play view.

use gpui::{Context, KeyDownEvent, Window};
use kingfisher_app::play_engine::PlayScreen;

use super::PlayEngineView;
use super::build_commands::build_commands;
use crate::assign_keys::pressed_command;
use crate::translate_text::Language;

impl PlayEngineView {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() {
            if event.keystroke.key.as_str() == "escape" {
                window.prevent_default();
                cx.stop_propagation();
                self.cancel_dialog(window, cx);
            }
            return;
        }
        if self
            .opening
            .update(cx, |opening, cx| opening.handle_key(event, window, cx))
        {
            return;
        }
        let in_game = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| matches!(snapshot.screen, PlayScreen::Game(_)));
        if !in_game || self.board.read(cx).is_entering() {
            return;
        }
        let commands = build_commands(self.snapshot.as_ref(), Language::current(cx));
        let commands = commands
            .iter()
            .map(|entry| ((entry.id, entry.enabled), entry.key));
        let Some((command, enabled)) = pressed_command(commands, &event.keystroke, cx) else {
            return;
        };
        if !enabled {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.execute_command(command, window, cx);
    }
}
