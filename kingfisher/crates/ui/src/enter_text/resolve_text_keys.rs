//! Keyboard handling for the text input view.

use gpui::{ClipboardItem, Context, KeyDownEvent, Window};

use super::render_text_input::TextInputView;

impl TextInputView {
    fn undo_or_redo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let changed = if redo {
            self.editor.redo()
        } else {
            self.editor.undo()
        };
        self.after_edit(changed, window, cx);
        true
    }

    fn handle_shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event.keystroke.key.as_str() {
            "a" => {
                self.editor.select_all();
                self.after_selection(window, cx);
                true
            }
            "c" => {
                if let Some(text) = self.editor.copy() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                true
            }
            "x" => {
                if let Some(text) = self.editor.cut() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.after_edit(true, window, cx);
                }
                true
            }
            "v" => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let changed = self.editor.paste(&text);
                    self.after_edit(changed, window, cx);
                }
                true
            }
            "z" if event.keystroke.modifiers.shift => self.undo_or_redo(true, window, cx),
            "z" => self.undo_or_redo(false, window, cx),
            "y" => self.undo_or_redo(true, window, cx),
            _ => false,
        }
    }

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
