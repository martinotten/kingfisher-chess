//! Materializing a pending tab after checking its file off the UI thread.

use kingfisher_domain::game_tree::GameTree;
use kingfisher_domain::parse_pgn::parse_game;

use crate::arrange_tabs::{ArrangeTabsError, PendingGame, TabContent, TabId, Tabs};
use crate::edit_game::{EditedGame, GameOrigin, Orientation};
use crate::locate_game::TabIssue;

use super::port::SessionFilePort;

/// A sendable request to check and parse one pending restored tab.
pub struct ActivateTab {
    tab_id: TabId,
    pending: PendingGame,
}

/// The parsed content of a pending tab, ready to install on the UI thread.
pub struct ActivatedTab {
    tab_id: TabId,
    tree: GameTree,
    origin: GameOrigin,
    orientation: Orientation,
    selected: Vec<usize>,
    unsaved: bool,
    issue: Option<TabIssue>,
}

impl ActivateTab {
    /// Identity of the tab this request materializes.
    pub const fn tab_id(&self) -> TabId {
        self.tab_id
    }

    /// Hashes the file when its time changed and parses the stored PGN.
    /// Run this on any thread.
    pub fn run(self, port: &dyn SessionFilePort) -> ActivatedTab {
        let pending = self.pending;
        let PendingGame {
            pgn,
            origin,
            orientation,
            selected,
            unsaved,
            mut issue,
            needs_hash,
        } = pending;
        if needs_hash {
            issue = check_hash(&origin, port);
        }
        ActivatedTab {
            tab_id: self.tab_id,
            tree: parse_game(&pgn).tree,
            origin,
            orientation,
            selected,
            unsaved,
            issue,
        }
    }
}

impl ActivatedTab {
    /// Identity of the tab this result belongs to.
    pub const fn tab_id(&self) -> TabId {
        self.tab_id
    }

    /// File problem found while hashing, if any.
    pub const fn issue(&self) -> Option<&TabIssue> {
        self.issue.as_ref()
    }
}

fn check_hash(origin: &GameOrigin, port: &dyn SessionFilePort) -> Option<TabIssue> {
    let GameOrigin::File(place) = origin else {
        return None;
    };
    let path = place.path.clone();
    match port.file_stamp(&place.path) {
        Ok(Some(stamp)) if stamp.has_same_content(&place.stamp) => None,
        Ok(Some(_)) => Some(TabIssue::FileChanged { path }),
        Ok(None) => Some(TabIssue::FileMissing { path }),
        Err(_) => Some(TabIssue::FileUnreadable { path }),
    }
}

/// Activates `tab_id` and snapshots a pending game into a sendable request.
///
/// # Errors
///
/// Returns an error for an unknown tab.
pub fn take_activation(
    tabs: &mut Tabs,
    tab_id: TabId,
) -> Result<Option<ActivateTab>, ArrangeTabsError> {
    tabs.activate(tab_id)?;
    let pending = match tabs.tab(tab_id).map(|tab| tab.content()) {
        Some(TabContent::Pending(pending)) => pending.clone(),
        _ => return Ok(None),
    };
    Ok(Some(ActivateTab { tab_id, pending }))
}

/// Installs an activation result into its still-pending tab on the UI thread.
/// Returns whether the result was installed.
///
/// # Errors
///
/// Returns an error for an unknown tab.
pub fn apply_activation(tabs: &mut Tabs, result: ActivatedTab) -> Result<bool, ArrangeTabsError> {
    let still_pending = tabs.tab(result.tab_id).is_some_and(|tab| tab.is_pending());
    if !still_pending {
        if tabs.tab(result.tab_id).is_none() {
            return Err(ArrangeTabsError::UnknownTab(result.tab_id));
        }
        return Ok(false);
    }
    let mut game = EditedGame::from_restored(result.tree, result.origin, result.unsaved);
    game.set_orientation(result.orientation);
    game.set_file_issue(result.issue);
    game.go_to_path(&result.selected);
    tabs.replace_content(result.tab_id, TabContent::game(game))?;
    Ok(true)
}
