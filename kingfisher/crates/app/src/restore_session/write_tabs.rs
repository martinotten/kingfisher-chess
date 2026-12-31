//! Turns live tabs into the versioned session snapshot.

use std::collections::HashMap;

use crate::arrange_tabs::{TabContent, TabId, Tabs};
use crate::edit_game::{EditedGame, GameOrigin, Orientation};
use kingfisher_domain::game_tree::GameTree;

use super::error::RestoreSessionError;
use super::store_session::{StoredContent, StoredFile, encode_session};

/// One activity game kept in the session file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityGame {
    /// The game in PGN form.
    pub pgn: String,
    /// Board orientation stored with the game.
    pub orientation: Orientation,
}

impl ActivityGame {
    /// Captures a game tree as PGN together with its board orientation.
    pub fn from_tree(tree: GameTree, orientation: Orientation) -> Self {
        let game = EditedGame::from_restored(tree, GameOrigin::New, true);
        Self {
            pgn: game.pgn(),
            orientation,
        }
    }
}

fn stored_content(
    tab: &crate::arrange_tabs::Tab,
    activity_games: &HashMap<TabId, ActivityGame>,
) -> StoredContent {
    match tab.content() {
        TabContent::Start => StoredContent::Start,
        TabContent::Game(game) => StoredContent::Game {
            pgn: game.cached_pgn().as_str().to_owned(),
            origin: game.origin().clone(),
            orientation: game.orientation(),
            selected: game.selected_path(),
            unsaved: game.is_unsaved(),
        },
        TabContent::Pending(pending) => StoredContent::Game {
            pgn: pending.pgn.clone(),
            origin: pending.origin.clone(),
            orientation: pending.orientation,
            selected: pending.selected.clone(),
            unsaved: pending.unsaved,
        },
        TabContent::Activity(kind) => {
            let game = activity_games.get(&tab.id());
            StoredContent::Activity {
                kind: kind.key().to_owned(),
                pgn: game.map(|game| game.pgn.clone()),
                orientation: game.map_or(Orientation::White, |game| game.orientation),
            }
        }
    }
}

fn stored_names(tabs: &Tabs) -> Vec<Option<String>> {
    let names = tabs.tabs().iter().map(|tab| tab.name().map(str::to_owned));
    let names: Vec<_> = names.collect();
    if names.iter().any(Option::is_some) {
        names
    } else {
        Vec::new()
    }
}

pub(super) fn snapshot_bytes(
    tabs: &Tabs,
    activity_games: &HashMap<TabId, ActivityGame>,
) -> Result<Vec<u8>, RestoreSessionError> {
    let mut stored_tabs: Vec<StoredContent> = tabs
        .tabs()
        .iter()
        .map(|tab| stored_content(tab, activity_games))
        .collect();
    if stored_tabs.is_empty() {
        stored_tabs.push(StoredContent::Start);
    }
    let active = tabs
        .active()
        .and_then(|id| tabs.tabs().iter().position(|tab| tab.id() == id))
        .unwrap_or(0);
    encode_session(&StoredFile {
        version: super::error::SESSION_VERSION,
        tabs: stored_tabs,
        active,
        names: stored_names(tabs),
    })
}
