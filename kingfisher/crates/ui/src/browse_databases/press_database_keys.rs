use gpui::{Context, KeyDownEvent, Window, px};

use super::{ManageDatabasesEvent, ManageDatabasesView, ROW_HEIGHT};
use crate::apply_theme::Theme;
use crate::navigate_rows::{reveal_row, target_row};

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
        let key = event.keystroke.key.as_str();
        let current = self.selected_index.or_else(|| {
            let selected = state.selected()?;
            let mut entries = state.entries().iter();
            entries.position(|entry| entry.path == selected)
        });
        if key == "enter" {
            let chosen = current.and_then(|index| state.entries().get(index));
            if let Some(entry) = chosen.filter(|entry| entry.is_usable()) {
                let path = entry.path.clone();
                self.emit(ManageDatabasesEvent::OpenDatabase(path), cx);
            }
            return;
        }
        let Some(next) = target_row(key, current, state.entries().len()) else {
            return;
        };
        if let Some(entry) = state.entries().get(next) {
            let path = entry.path.clone();
            self.selected_index = Some(next);
            reveal_row(
                &self.list_state,
                next,
                px(Theme::current(cx).grow(ROW_HEIGHT)),
            );
            self.emit(ManageDatabasesEvent::Select(path), cx);
        }
    }
}
