//! The open tabs: their content, order, active tab and closed-tab history.

mod arrange_pages;
mod store_tabs;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::locate_game::WriteOrder;
pub use arrange_pages::{Page, Pages};
use store_tabs::Tab as StoredTab;
pub use store_tabs::{PendingGame, Tab, TabContent, TabId, TabTitle};

/// Maximum number of closed tabs kept for reopening.
pub const CLOSED_LIMIT: usize = 20;

/// Why a tab operation was refused.
#[derive(Debug, thiserror::Error)]
pub enum ArrangeTabsError {
    /// The tab id is not open.
    #[error("unknown tab {0}")]
    UnknownTab(TabId),
    /// A reorder target is outside the tab list.
    #[error("tab position {0} is out of range")]
    InvalidPosition(usize),
}

/// Result of asking to close one or more tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseOutcome {
    /// The tabs closed; their ids are listed in closing order.
    Closed(Vec<TabId>),
    /// These changed tabs need a save/discard/cancel decision first.
    NeedsDecision(Vec<TabId>),
}

struct ClosedTab {
    content: TabContent,
}

/// All open tabs with order, active selection and a bounded reopen history.
pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    next_id: u64,
    closed: Vec<ClosedTab>,
    file_orders: HashMap<std::path::PathBuf, WriteOrder>,
    renamed: Vec<(std::path::PathBuf, std::path::PathBuf)>,
    removed: Vec<std::path::PathBuf>,
}

impl Default for Tabs {
    fn default() -> Self {
        Self::new()
    }
}

impl Tabs {
    /// Creates the initial window with one empty start tab.
    pub fn new() -> Self {
        let mut tabs = Self {
            tabs: Vec::new(),
            active: None,
            next_id: 1,
            closed: Vec::new(),
            file_orders: HashMap::new(),
            renamed: Vec::new(),
            removed: Vec::new(),
        };
        tabs.open(TabContent::Start);
        tabs
    }

    fn next_id(&mut self) -> TabId {
        let id = TabId::new(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn push_tab(&mut self, content: TabContent) -> TabId {
        let id = self.next_id();
        self.tabs.push(StoredTab { id, content });
        self.active = Some(id);
        id
    }

    /// Number of open tabs.
    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Whether no tab is open.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Open tabs in display order.
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The active tab id, if any tab is open.
    pub const fn active(&self) -> Option<TabId> {
        self.active
    }

    /// The active tab.
    pub fn active_tab(&self) -> Option<&Tab> {
        let id = self.active?;
        self.tab(id)
    }

    /// Looks up an open tab.
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    /// Looks up an open tab for editing.
    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    fn position(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// Opens `content`. A file game that is already open is activated instead.
    pub fn open(&mut self, content: TabContent) -> TabId {
        if let Some(existing) = self.find_open_file(&content) {
            self.active = Some(existing);
            return existing;
        }
        self.open_new(content)
    }

    /// Opens `content` as its own new tab even when the same file game is
    /// already open elsewhere.
    pub fn open_new(&mut self, content: TabContent) -> TabId {
        self.push_tab(content)
    }

    fn find_open_file(&self, content: &TabContent) -> Option<TabId> {
        let place = content.file_place()?;
        self.tabs.iter().find_map(|tab| {
            let open = tab.content.file_place()?;
            (open.path == place.path && open.index == place.index).then_some(tab.id)
        })
    }

    /// Replaces the content of an open tab, turning a placeholder into a
    /// materialized tab.
    ///
    /// # Errors
    ///
    /// Returns [`ArrangeTabsError::UnknownTab`] for a closed id.
    pub fn replace_content(
        &mut self,
        id: TabId,
        content: TabContent,
    ) -> Result<(), ArrangeTabsError> {
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or(ArrangeTabsError::UnknownTab(id))?;
        tab.content = content;
        Ok(())
    }

    /// Applies a finished save to every tab of that file: the saving tab gets
    /// the new place and save point, all other open and closed tabs of the
    /// same path only get the new file stamp so their game keeps its place.
    pub fn apply_saved(&mut self, tab_id: TabId, saved: &crate::locate_game::SavedUpdate) {
        let Some(saved) = self.resolve_saved(saved) else {
            return;
        };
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
                tab.content.apply_saved(&saved, true);
            } else if newest {
                tab.content.apply_saved(&saved, false);
            }
        }
        if newest {
            for closed in &mut self.closed {
                closed.content.apply_saved(&saved, false);
            }
        }
    }

    fn resolve_saved(
        &self,
        saved: &crate::locate_game::SavedUpdate,
    ) -> Option<crate::locate_game::SavedUpdate> {
        let mut path = saved.place.path.clone();
        for (from, to) in &self.renamed {
            if let Some(remapped) = crate::locate_game::remap_path(&path, from, to) {
                path = remapped;
            }
        }
        if self.removed.iter().any(|removed| path.starts_with(removed)) {
            return None;
        }
        if path == saved.place.path {
            return Some(saved.clone());
        }
        let mut resolved = saved.clone();
        resolved.place.path = path;
        Some(resolved)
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
        self.renamed.push((from.to_path_buf(), to.to_path_buf()));
    }

    /// Marks every open and closed tab whose file lies below `removed` as missing.
    pub fn remove_path(&mut self, removed: &std::path::Path) {
        for tab in &mut self.tabs {
            tab.content.mark_missing(removed);
        }
        for closed in &mut self.closed {
            closed.content.mark_missing(removed);
        }
        self.removed.push(removed.to_path_buf());
    }

    /// Removes all tabs and closed history without reusing tab ids.
    pub fn clear(&mut self) {
        self.tabs.clear();
        self.active = None;
        self.closed.clear();
        self.file_orders.clear();
        self.renamed.clear();
        self.removed.clear();
    }

    /// Activates an open tab.
    ///
    /// # Errors
    ///
    /// Returns [`ArrangeTabsError::UnknownTab`] for a closed id.
    pub fn activate(&mut self, id: TabId) -> Result<(), ArrangeTabsError> {
        if self.position(id).is_none() {
            return Err(ArrangeTabsError::UnknownTab(id));
        }
        self.active = Some(id);
        Ok(())
    }

    /// Moves a tab to `to` (zero-based position in the resulting list).
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown id or a position past the end.
    pub fn reorder(&mut self, id: TabId, to: usize) -> Result<(), ArrangeTabsError> {
        let from = self.position(id).ok_or(ArrangeTabsError::UnknownTab(id))?;
        if to >= self.tabs.len() {
            return Err(ArrangeTabsError::InvalidPosition(to));
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        Ok(())
    }

    fn remove(&mut self, id: TabId) -> Result<Tab, ArrangeTabsError> {
        let position = self.position(id).ok_or(ArrangeTabsError::UnknownTab(id))?;
        let tab = self.tabs.remove(position);
        if self.active == Some(id) {
            self.active = self
                .tabs
                .get(position)
                .or_else(|| {
                    position
                        .checked_sub(1)
                        .and_then(|index| self.tabs.get(index))
                })
                .map(|tab| tab.id);
        }
        Ok(tab)
    }

    fn remember_closed(&mut self, tab: Tab) {
        self.closed.push(ClosedTab {
            content: tab.content,
        });
        if self.closed.len() > CLOSED_LIMIT {
            self.closed.remove(0);
        }
    }

    /// Closes `id` if it is clean; a changed tab needs a decision first.
    ///
    /// # Errors
    ///
    /// Returns [`ArrangeTabsError::UnknownTab`] for a closed id.
    pub fn close(&mut self, id: TabId) -> Result<CloseOutcome, ArrangeTabsError> {
        let tab = self.tab(id).ok_or(ArrangeTabsError::UnknownTab(id))?;
        if tab.content.needs_decision() {
            return Ok(CloseOutcome::NeedsDecision(vec![id]));
        }
        let removed = self.remove(id)?;
        self.remember_closed(removed);
        Ok(CloseOutcome::Closed(vec![id]))
    }

    /// Closes `id` regardless of unsaved changes after the user confirmed.
    ///
    /// # Errors
    ///
    /// Returns [`ArrangeTabsError::UnknownTab`] for a closed id.
    pub fn close_discard(&mut self, id: TabId) -> Result<(), ArrangeTabsError> {
        let removed = self.remove(id)?;
        self.remember_closed(removed);
        Ok(())
    }

    /// Closes every tab except `keep` if all others are clean.
    ///
    /// # Errors
    ///
    /// Returns [`ArrangeTabsError::UnknownTab`] when `keep` is not open.
    pub fn close_others(&mut self, keep: TabId) -> Result<CloseOutcome, ArrangeTabsError> {
        if self.position(keep).is_none() {
            return Err(ArrangeTabsError::UnknownTab(keep));
        }
        let changed: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.id != keep && tab.content.needs_decision())
            .map(|tab| tab.id)
            .collect();
        if !changed.is_empty() {
            return Ok(CloseOutcome::NeedsDecision(changed));
        }
        let closed = self.close_other_tabs(keep)?;
        Ok(CloseOutcome::Closed(closed))
    }

    /// Closes every tab except `keep` after the user confirmed discarding.
    ///
    /// # Errors
    ///
    /// Returns [`ArrangeTabsError::UnknownTab`] when `keep` is not open.
    pub fn close_others_discard(&mut self, keep: TabId) -> Result<Vec<TabId>, ArrangeTabsError> {
        if self.position(keep).is_none() {
            return Err(ArrangeTabsError::UnknownTab(keep));
        }
        self.close_other_tabs(keep)
    }

    fn close_other_tabs(&mut self, keep: TabId) -> Result<Vec<TabId>, ArrangeTabsError> {
        let others: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.id != keep)
            .map(|tab| tab.id)
            .collect();
        for id in &others {
            let removed = self.remove(*id)?;
            self.remember_closed(removed);
        }
        self.active = Some(keep);
        Ok(others)
    }

    /// Whether closing the window needs a save or discard decision for any
    /// open tab. Unsaved edits and unresolved file issues both ask.
    pub fn needs_decision(&self) -> bool {
        self.tabs.iter().any(|tab| tab.content.needs_decision())
    }

    /// Reopens the most recently closed tab with a fresh id as its own tab,
    /// even when a game of the same file is open elsewhere.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        self.closed
            .pop()
            .map(|closed| self.push_tab(closed.content))
    }

    /// Number of tabs available for reopening.
    pub fn closed_count(&self) -> usize {
        self.closed.len()
    }

    /// Activates the next tab, wrapping around.
    pub fn next_tab(&mut self) -> Option<TabId> {
        self.step_tab(1)
    }

    /// Activates the previous tab, wrapping around.
    pub fn previous_tab(&mut self) -> Option<TabId> {
        self.step_tab(-1)
    }

    fn step_tab(&mut self, offset: isize) -> Option<TabId> {
        if self.tabs.is_empty() {
            return None;
        }
        let current = self.active.and_then(|id| self.position(id)).unwrap_or(0);
        let count = self.tabs.len() as isize;
        let next = (current as isize + offset).rem_euclid(count) as usize;
        let id = self.tabs.get(next)?.id;
        self.active = Some(id);
        Some(id)
    }
}
