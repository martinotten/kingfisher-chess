//! The open tabs: their content, order, active tab and closed-tab history.

use std::fmt;

use crate::edit_game::{EditedGame, GameOrigin};

/// Maximum number of closed tabs kept for reopening.
pub const CLOSED_LIMIT: usize = 20;

/// Identity of one tab. Never reused inside one [`Tabs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(u64);

impl TabId {
    /// The numeric value, for persistence and tests.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for TabId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// What a tab shows. Other flows add their own variants over time.
pub enum TabContent {
    /// The empty start page of a new tab.
    Start,
    /// One editable game.
    Game(Box<EditedGame>),
}

impl TabContent {
    /// Wraps an edited game in its tab content.
    pub fn game(game: EditedGame) -> Self {
        Self::Game(Box::new(game))
    }

    /// The edited game when this tab shows one.
    pub fn as_game(&self) -> Option<&EditedGame> {
        match self {
            Self::Game(game) => Some(game),
            Self::Start => None,
        }
    }

    /// Mutable access to the edited game when this tab shows one.
    pub fn as_game_mut(&mut self) -> Option<&mut EditedGame> {
        match self {
            Self::Game(game) => Some(game),
            Self::Start => None,
        }
    }

    /// Whether this tab has changes that need a decision before closing.
    pub fn is_unsaved(&self) -> bool {
        match self {
            Self::Start => false,
            Self::Game(game) => game.is_unsaved(),
        }
    }

    fn file_place(&self) -> Option<&crate::open_game::FilePlace> {
        match self {
            Self::Start => None,
            Self::Game(game) => match game.origin() {
                GameOrigin::File(place) => Some(place),
                _ => None,
            },
        }
    }

    fn default_title(&self) -> String {
        match self {
            Self::Start => "New tab".to_owned(),
            Self::Game(game) => title_for_origin(game.origin()),
        }
    }
}

fn title_for_origin(origin: &GameOrigin) -> String {
    match origin {
        GameOrigin::File(place) => {
            let name = place
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "game.pgn".to_owned());
            if place.index == 0 {
                name
            } else {
                format!("{name} · {}", place.index.saturating_add(1))
            }
        }
        GameOrigin::New | GameOrigin::Database(_) => "New game".to_owned(),
    }
}

/// One open tab.
pub struct Tab {
    id: TabId,
    title: String,
    content: TabContent,
}

impl Tab {
    /// Unique identity of this tab.
    pub const fn id(&self) -> TabId {
        self.id
    }

    /// Display title of this tab.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Editable title of this tab.
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
    }

    /// What this tab shows.
    pub const fn content(&self) -> &TabContent {
        &self.content
    }

    /// Mutable access to what this tab shows.
    pub fn content_mut(&mut self) -> &mut TabContent {
        &mut self.content
    }
}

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
    title: String,
    content: TabContent,
}

/// All open tabs with order, active selection and a bounded reopen history.
pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    next_id: u64,
    closed: Vec<ClosedTab>,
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
        };
        tabs.open(TabContent::Start);
        tabs
    }

    fn next_id(&mut self) -> TabId {
        let id = TabId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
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
        let title = content.default_title();
        self.open_titled(content, title)
    }

    /// Opens `content` with an explicit title, activating an already open file
    /// game instead of duplicating it.
    pub fn open_titled(&mut self, content: TabContent, title: String) -> TabId {
        if let Some(existing) = self.find_open_file(&content) {
            self.active = Some(existing);
            return existing;
        }
        let id = self.next_id();
        self.tabs.push(Tab { id, title, content });
        self.active = Some(id);
        id
    }

    fn find_open_file(&self, content: &TabContent) -> Option<TabId> {
        let place = content.file_place()?;
        self.tabs.iter().find_map(|tab| {
            let open = tab.content.file_place()?;
            (open.path == place.path && open.index == place.index).then_some(tab.id)
        })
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
            title: tab.title,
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
        if tab.content.is_unsaved() {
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
            .filter(|tab| tab.id != keep && tab.content.is_unsaved())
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

    /// Reopens the most recently closed tab with a fresh id.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        self.closed.pop().map(|closed| {
            let content = closed.content;
            let title = closed.title;
            self.open_titled(content, title)
        })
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

#[cfg(test)]
mod tests;
