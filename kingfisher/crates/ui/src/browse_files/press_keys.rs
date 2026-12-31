//! Keyboard navigation and dialog shortcuts of the Files page.

use gpui::{Context, Focusable, KeyDownEvent, Window};

use super::{BrowseFilesView, FilesDialog};

impl BrowseFilesView {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if self.dialog.is_some() {
            if key == "escape" {
                window.prevent_default();
                cx.stop_propagation();
                self.close_dialog(cx);
            } else if key == "enter" && matches!(self.dialog, Some(FilesDialog::Remove { .. })) {
                window.prevent_default();
                cx.stop_propagation();
                self.confirm_dialog(cx);
            }
            return;
        }
        if self
            .search
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
        {
            return;
        }
        if self.handle_tree_key(event, window, cx) {
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn handle_tree_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        match key {
            "up" => self.move_selection(-1, cx),
            "down" => self.move_selection(1, cx),
            "home" => self.select_position(0, cx),
            "end" => self.select_position(self.visible.len().saturating_sub(1), cx),
            "enter" => self.open_selected(cx),
            "delete" | "backspace" => self.request_remove(window, cx),
            "space" => self.append_search(" ", cx),
            _ => return self.append_typed_key(event, cx),
        }
        true
    }

    fn append_typed_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.alt || modifiers.function {
            return false;
        }
        let key = event.keystroke.key.as_str();
        if key.chars().count() != 1 {
            return false;
        }
        self.append_search(key, cx);
        true
    }

    fn append_search(&mut self, text: &str, cx: &mut Context<Self>) {
        let query = format!("{}{text}", self.query);
        self.search
            .update(cx, |input, cx| input.set_text(&query, cx));
        self.query = query.clone();
        self.browser.set_search(query);
        self.browser.clear_selection();
        self.rebuild_visible(cx);
    }

    fn move_selection(&mut self, offset: isize, cx: &mut Context<Self>) {
        if self.visible.is_empty() {
            return;
        }
        let current = self
            .browser
            .selected()
            .and_then(|selected| self.visible.iter().position(|row| &row.path == selected));
        let next = match (current, offset) {
            (Some(index), offset) => {
                (index as isize + offset).clamp(0, self.visible.len() as isize - 1) as usize
            }
            (None, offset) if offset < 0 => 0,
            (None, _) => 0,
        };
        self.select_position(next, cx);
    }

    fn select_position(&mut self, position: usize, cx: &mut Context<Self>) {
        let Some(row) = self.visible.get(position) else {
            return;
        };
        let path = row.path.clone();
        self.list_state.scroll_to_reveal_item(position);
        self.browser.select(&path);
        self.rebuild_visible(cx);
    }

    fn request_remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.selected_row().cloned() else {
            return;
        };
        self.open_dialog(
            FilesDialog::Remove {
                path: row.path,
                name: row.name,
            },
            window,
            cx,
        );
    }
}
