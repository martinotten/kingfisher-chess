//! Materializing a pending tab and checking its file in separate requests.

use kingfisher_domain::game_tree::GameTree;
use kingfisher_domain::parse_pgn::parse_game;

use crate::arrange_tabs::{ArrangeTabsError, PendingGame, TabContent, TabId, Tabs};
use crate::edit_game::{EditedGame, GameOrigin};
use crate::locate_game::{FilePlace, TabIssue};

use super::port::SessionFilePort;

/// A sendable request to parse one pending restored tab, without file I/O.
pub struct ActivateTab {
    tab_id: TabId,
    pgn: String,
}

/// The parsed content of a pending tab, ready to install on the UI thread.
pub struct ActivatedTab {
    tab_id: TabId,
    tree: GameTree,
}

impl ActivateTab {
    /// Identity of the tab this request materializes.
    pub const fn tab_id(&self) -> TabId {
        self.tab_id
    }

    /// Parses the stored PGN. Run this on any thread; it never touches files.
    pub fn run(self) -> ActivatedTab {
        ActivatedTab {
            tab_id: self.tab_id,
            tree: parse_game(&self.pgn).tree,
        }
    }
}

impl ActivatedTab {
    /// Identity of the tab this result belongs to.
    pub const fn tab_id(&self) -> TabId {
        self.tab_id
    }
}

fn tab_place(tab: &TabContent) -> Option<FilePlace> {
    let origin = match tab {
        TabContent::Start => return None,
        TabContent::Game(game) => game.origin(),
        TabContent::Pending(pending) => &pending.origin,
    };
    match origin {
        GameOrigin::File(place) => Some(place.clone()),
        _ => None,
    }
}

/// Activates `tab_id` and snapshots a pending game into a parse request.
///
/// # Errors
///
/// Returns an error for an unknown tab.
pub fn take_activation(
    tabs: &mut Tabs,
    tab_id: TabId,
) -> Result<Option<ActivateTab>, ArrangeTabsError> {
    tabs.activate(tab_id)?;
    let pgn = match tabs.tab(tab_id).map(|tab| tab.content()) {
        Some(TabContent::Pending(pending)) => pending.pgn.clone(),
        _ => return Ok(None),
    };
    Ok(Some(ActivateTab { tab_id, pgn }))
}

/// Installs an activation result into its still-pending tab on the UI thread.
/// Returns whether the result was installed.
///
/// # Errors
///
/// Returns an error for an unknown tab.
pub fn apply_activation(tabs: &mut Tabs, result: ActivatedTab) -> Result<bool, ArrangeTabsError> {
    let Some(tab) = tabs.tab(result.tab_id) else {
        return Err(ArrangeTabsError::UnknownTab(result.tab_id));
    };
    let Some(pending) = tab.content().as_pending() else {
        return Ok(false);
    };
    let mut game = build_game(pending, result.tree);
    game.set_orientation(pending.orientation);
    game.go_to_path(&pending.selected);
    tabs.replace_content(result.tab_id, TabContent::game(game))?;
    Ok(true)
}

fn build_game(pending: &PendingGame, tree: GameTree) -> EditedGame {
    let mut game = EditedGame::from_restored(tree, pending.origin.clone(), pending.unsaved);
    game.set_file_issue(pending.issue.clone());
    game
}

/// A sendable request to check the file of a tab for missing, changed or
/// unreadable content.
pub struct CheckTab {
    tab_id: TabId,
    place: FilePlace,
}

/// The file check result, ready to set or clear a tab's issue on the UI thread.
pub struct CheckedTab {
    tab_id: TabId,
    place: FilePlace,
    issue: Option<TabIssue>,
}

impl CheckTab {
    /// Identity of the tab this request checks.
    pub const fn tab_id(&self) -> TabId {
        self.tab_id
    }

    /// Hashes the file in `port`; run this on any thread.
    pub fn run(self, port: &dyn SessionFilePort) -> CheckedTab {
        let path = self.place.path.clone();
        let issue = match port.file_stamp(&path) {
            Ok(Some(stamp)) if stamp.has_same_content(&self.place.stamp) => None,
            Ok(Some(_)) => Some(TabIssue::FileChanged { path }),
            Ok(None) => Some(TabIssue::FileMissing { path }),
            Err(_) => Some(TabIssue::FileUnreadable { path }),
        };
        CheckedTab {
            tab_id: self.tab_id,
            place: self.place,
            issue,
        }
    }
}

impl CheckedTab {
    /// Identity of the tab this result belongs to.
    pub const fn tab_id(&self) -> TabId {
        self.tab_id
    }

    /// File problem found while checking, if any.
    pub const fn issue(&self) -> Option<&TabIssue> {
        self.issue.as_ref()
    }
}

/// Takes a sendable check request for the file of `tab_id`, if it has one.
///
/// # Errors
///
/// Returns an error for an unknown tab.
pub fn take_check(tabs: &Tabs, tab_id: TabId) -> Result<Option<CheckTab>, ArrangeTabsError> {
    let tab = tabs
        .tab(tab_id)
        .ok_or(ArrangeTabsError::UnknownTab(tab_id))?;
    let Some(place) = tab_place(tab.content()) else {
        return Ok(None);
    };
    Ok(Some(CheckTab { tab_id, place }))
}

/// Sets or clears the file issue of a tab on the UI thread. A stale result
/// for an older stamp of the same file is ignored.
///
/// # Errors
///
/// Returns an error for an unknown tab.
pub fn apply_check(tabs: &mut Tabs, result: CheckedTab) -> Result<bool, ArrangeTabsError> {
    let tab = tabs
        .tab_mut(result.tab_id)
        .ok_or(ArrangeTabsError::UnknownTab(result.tab_id))?;
    let current = tab_place(tab.content());
    if current.as_ref() != Some(&result.place) {
        return Ok(false);
    }
    match tab.content_mut() {
        TabContent::Game(game) => game.set_file_issue(result.issue),
        TabContent::Pending(pending) => pending.issue = result.issue,
        TabContent::Start => return Ok(false),
    }
    Ok(true)
}
