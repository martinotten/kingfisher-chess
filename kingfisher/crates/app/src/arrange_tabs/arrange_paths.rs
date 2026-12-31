//! Keeping open tabs, history and write order attached to renamed files.

use kingfisher_domain::edit_tree::Revision;

use super::{TabId, Tabs};
use crate::edit_game::DatabasePlace;

impl Tabs {
    /// Applies a finished save to every tab of that file: the saving tab gets
    /// the new place and save point, all other open and closed tabs of the
    /// same path only get the new file stamp so their game keeps its place.
    pub fn apply_saved(&mut self, tab_id: TabId, saved: &crate::locate_game::SavedUpdate) {
        let newest = self
            .file_orders
            .get(&saved.place.path)
            .is_none_or(|last| saved.order > *last);
        if newest {
            self.file_orders
                .insert(saved.place.path.clone(), saved.order);
        }
        for tab in &mut self.tabs {
            if tab.id == tab_id {
                tab.content.apply_saved(saved, true);
            } else if newest {
                tab.content.apply_saved(saved, false);
            }
        }
        if newest {
            for closed in &mut self.closed {
                closed.content.apply_saved(saved, false);
            }
        }
    }

    /// Ties a tab to the database game that `revision` of its game was written to.
    pub fn apply_inserted(&mut self, tab_id: TabId, place: DatabasePlace, revision: Revision) {
        let tab = self.tab_mut(tab_id);
        if let Some(game) = tab.and_then(|tab| tab.content.as_game_mut()) {
            game.apply_inserted_place(revision, place);
        }
    }

    /// Rewrites every open, closed and ordered file path after a file or folder rename.
    pub fn rename_path(&mut self, from: &std::path::Path, to: &std::path::Path) {
        for tab in &mut self.tabs {
            tab.content.rename_path(from, to);
        }
        for closed in &mut self.closed {
            closed.content.rename_path(from, to);
        }
        let orders = std::mem::take(&mut self.file_orders);
        for (path, order) in orders {
            let target = crate::locate_game::remap_path(&path, from, to).unwrap_or(path);
            let slot = self.file_orders.entry(target).or_insert(order);
            if order > *slot {
                *slot = order;
            }
        }
    }

    /// Marks every open and closed tab whose file lies below `removed` as missing.
    pub fn remove_path(&mut self, removed: &std::path::Path) {
        for tab in &mut self.tabs {
            tab.content.mark_missing(removed);
        }
        for closed in &mut self.closed {
            closed.content.mark_missing(removed);
        }
        let orders = std::mem::take(&mut self.file_orders);
        for (path, order) in orders {
            if !path.starts_with(removed) {
                self.file_orders.insert(path, order);
            }
        }
    }
}
