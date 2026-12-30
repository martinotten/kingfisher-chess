//! Turns live tabs into the versioned session snapshot.

use crate::arrange_tabs::{TabContent, Tabs};

use super::error::RestoreSessionError;
use super::store_session::{StoredContent, StoredFile, encode_session};

fn stored_content(content: &TabContent) -> StoredContent {
    match content {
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
            unsaved: pending.unsaved || pending.issue.is_some(),
        },
    }
}

pub(super) fn snapshot_bytes(tabs: &Tabs) -> Result<Vec<u8>, RestoreSessionError> {
    let mut stored_tabs: Vec<StoredContent> = tabs
        .tabs()
        .iter()
        .map(|tab| stored_content(tab.content()))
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
    })
}
