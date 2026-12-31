//! Keyboard handling for the text input view.

use gpui::{Context, KeyDownEvent, Window};

use super::render_text_input::TextInputView;

impl TextInputView {
    pub(super) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_disabled() {
            return;
        }
        if event.keystroke.modifiers.secondary(cx) && self.handle_shortcut(event, window, cx) {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        let handled = self.handle_plain_key(event, window, cx);
        if handled {
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn handle_plain_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        match key {
            "backspace" => {
                let changed = self.editor.backspace();
                self.after_edit(changed, window, cx);
                true
            }
            "delete" => {
                let changed = self.editor.delete();
                self.after_edit(changed, window, cx);
                true
            }
            "enter" if self.editor.is_multiline() => {
                self.handle_multiline_enter(modifiers, window, cx);
                true
            }
            "enter" => {
                if let Some(handler) = self.on_submit.clone() {
                    handler(self.editor.text().to_owned(), window, cx);
                }
                cx.notify();
                true
            }
            "escape" if self.editor.marked_range().is_some() => {
                self.editor.unmark();
                window.notify_text_input_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "escape" => false,
            _ => self.handle_movement(event, window, cx),
        }
    }

    fn handle_multiline_enter(
        &mut self,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let submit_modifier = modifiers.shift || modifiers.secondary(cx);
        if submit_modifier && let Some(handler) = self.on_submit.clone() {
            handler(self.editor.text().to_owned(), window, cx);
        } else {
            let changed = self.editor.insert("\n");
            self.after_edit(changed, window, cx);
        }
    }
}
