//! Global keys of the play view: Escape in the resign dialog and F for flip.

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
        if self.resign_dialog {
            if event.keystroke.key.as_str() == "escape" {
                window.prevent_default();
                cx.stop_propagation();
                self.cancel_resign(window, cx);
            }
            return;
        }
        let in_game = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| matches!(snapshot.screen, PlayScreen::Game(_)));
        if !in_game || self.board.read(cx).is_entering() {
            return;
        }
        if !plain_key(event) || !event.keystroke.key.eq_ignore_ascii_case("f") {
            return;
        }
        let language = Language::current(cx);
        if !self.command_entry(CommandId::Flip, language, cx).enabled {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.execute_command(CommandId::Flip, window, cx);
    }
}
