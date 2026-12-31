//! Global keys of the play view: Escape and F.

use gpui::{Context, KeyDownEvent, Window};
use kingfisher_app::play_engine::PlayScreen;

use super::PlayEngineView;
use super::build_commands::CommandId;
use crate::translate_text::Language;

fn plain_key(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    !modifiers.control
        && !modifiers.platform
        && !modifiers.alt
        && !modifiers.function
        && !modifiers.shift
}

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
        let command = match event.keystroke.key.to_ascii_lowercase().as_str() {
            "f" => CommandId::Flip,
            "escape" => CommandId::CancelPremove,
            _ => return,
        };
        let language = Language::current(cx);
        if !plain_key(event) || !self.command_entry(command, language, cx).enabled {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.execute_command(command, window, cx);
    }
}
