//! Keyboard navigation in the database lists and the board's Games tab.

use super::{DbPanelTab, DbTab};
use crate::{Page, PanelTab, Workspace};
use gpui::Context;

/// The row that Up or Down selects in a list of `len` rows. Up does nothing
/// without a selection.
pub(super) fn next_row(key: &str, selected: Option<usize>, len: usize) -> Option<usize> {
    match (key, selected) {
        ("down", None) => Some(0),
        ("down", Some(index)) => Some((index + 1).min(len.saturating_sub(1))),
        ("up", Some(index)) => Some(index.saturating_sub(1)),
        _ => None,
    }
}

impl Workspace {
    /// Handles `key` on the pages of this module. Returns whether it was used.
    pub(crate) fn databases_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let dialog_open = self.databases.add_open
            || self.databases.delete_confirm.is_some()
            || self.databases.delete_game_confirm.is_some()
            || self.databases.collection_dialog.is_some();
        if dialog_open {
            return false;
        }
        match self.page {
            Page::Databases => self.database_list_key(key, cx),
            Page::DatabaseView => self.database_view_key(key, cx),
            Page::Board if self.panel_tab == PanelTab::Database => self.database_panel_key(key, cx),
            _ => false,
        }
    }

    fn database_list_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let entries = self.database_filtered_entries(cx);
        if entries.is_empty() {
            return false;
        }
        let selected = self.databases.selected.as_ref();
        let current = entries
            .iter()
            .position(|entry| Some(&entry.path) == selected);
        match key {
            "down" | "up" => {
                let next = next_row(key, current, entries.len());
                if let Some(entry) = next.and_then(|index| entries.get(index)) {
                    self.database_select_entry(entry.path.clone(), cx);
                }
                true
            }
            "enter" => {
                let entry = current.and_then(|index| entries.get(index));
                let Some(entry) = entry.filter(|entry| entry.ready().is_some()) else {
                    return false;
                };
                self.database_open_view(entry.path.clone(), cx);
                true
            }
            _ => false,
        }
    }

    fn database_view_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.databases.view.as_ref() else {
            return false;
        };
        let tab = view.tab;
        let (len, selected) = match tab {
            DbTab::Games => (view.games.len(), view.selected_game),
            DbTab::Players => (view.players.len(), view.selected_player),
            DbTab::Tournaments => (view.tournaments.len(), view.selected_tournament),
        };
        match key {
            "down" | "up" if len > 0 => {
                if let Some(index) = next_row(key, selected, len) {
                    self.database_select_row(tab, index, cx);
                }
                true
            }
            "enter" => {
                if tab == DbTab::Games {
                    self.database_open_selected_game(cx);
                }
                true
            }
            _ => false,
        }
    }

    fn database_select_row(&mut self, tab: DbTab, index: usize, cx: &mut Context<Self>) {
        match tab {
            DbTab::Games => self.database_select_game(index, cx),
            DbTab::Players => self.database_select_player(index, cx),
            DbTab::Tournaments => self.database_select_tournament(index, cx),
        }
    }

    fn database_panel_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let panel = &self.databases.panel;
        if panel.tab != DbPanelTab::Games {
            return false;
        }
        match (key, panel.selected_game) {
            ("down" | "up", selected) if !panel.games.is_empty() => {
                if let Some(index) = next_row(key, selected, panel.games.len()) {
                    self.database_panel_select_game(index, cx);
                }
                true
            }
            ("enter", Some(index)) => {
                self.database_panel_open_game(index, cx);
                true
            }
            _ => false,
        }
    }
}
