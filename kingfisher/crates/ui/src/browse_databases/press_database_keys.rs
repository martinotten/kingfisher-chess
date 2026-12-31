use gpui::{Context, KeyDownEvent, Window};

use super::{ManageDatabasesEvent, ManageDatabasesView};

impl ManageDatabasesView {
    pub(super) fn on_game_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(snapshot) = self.state.as_ref() else {
            return;
        };
        let state = &snapshot.catalog;
        let len = state.entries().len();
        if len == 0 {
            return;
        }
        let current = self
            .selected_index
            .or_else(|| {
                state.selected().and_then(|selected| {
                    state
                        .entries()
                        .iter()
                        .position(|entry| entry.path == selected)
                })
            })
            .unwrap_or(0) as isize;
        if event.keystroke.key.as_str() == "enter" {
            if let Some(entry) = state.entries().get(current as usize)
                && entry.is_usable()
            {
                let path = entry.path.clone();
                self.emit(ManageDatabasesEvent::OpenDatabase(path), cx);
            }
            return;
        }
        let next = next_index(event.keystroke.key.as_str(), current, len);
        if let Some(entry) = state.entries().get(next) {
            let path = entry.path.clone();
            self.selected_index = Some(next);
            self.list_state.scroll_to_reveal_item(next);
            self.emit(ManageDatabasesEvent::Select(path), cx);
        }
    }
}

fn next_index(key: &str, current: isize, len: usize) -> usize {
    let next = match key {
        "down" => (current + 1).min(len as isize - 1),
        "up" => (current - 1).max(0),
        "home" => 0,
        "end" => len as isize - 1,
        _ => current,
    };
    next.clamp(0, len as isize - 1) as usize
}
