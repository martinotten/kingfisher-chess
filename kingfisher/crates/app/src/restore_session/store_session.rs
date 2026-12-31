//! The versioned JSON shape of the session file.

use serde::{Deserialize, Serialize};

use crate::edit_game::{GameOrigin, Orientation};

/// The content of one stored tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum StoredContent {
    Start,
    Game {
        pgn: String,
        origin: GameOrigin,
        orientation: Orientation,
        selected: Vec<usize>,
        unsaved: bool,
    },
    Activity {
        kind: String,
        #[serde(default)]
        pgn: Option<String>,
        #[serde(default)]
        orientation: Orientation,
    },
}

/// Complete session file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct StoredFile {
    pub(super) version: u64,
    pub(super) tabs: Vec<StoredContent>,
    pub(super) active: usize,
    /// Names the user gave, in the order of the tabs; short when none follow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) names: Vec<Option<String>>,
}

/// Result of checking the version and parsing a session file.
pub(super) enum ParsedSession {
    Valid(StoredFile),
    Newer(u64),
    Unreadable,
}

/// Reads the version before parsing the rest so a newer layout is recognized
/// and moved aside instead of being treated as damaged or overwritten.
pub(super) fn parse_session(bytes: &[u8]) -> ParsedSession {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return ParsedSession::Unreadable;
    };
    let Some(version) = value.get("version").and_then(serde_json::Value::as_u64) else {
        return ParsedSession::Unreadable;
    };
    if version > super::error::SESSION_VERSION {
        return ParsedSession::Newer(version);
    }
    if version != super::error::SESSION_VERSION {
        return ParsedSession::Unreadable;
    }
    match serde_json::from_value::<StoredFile>(value) {
        Ok(file) => ParsedSession::Valid(file),
        Err(_) => ParsedSession::Unreadable,
    }
}

/// Sorts out damaged active indices and an empty tab list.
pub(super) fn normalize_file(mut file: StoredFile) -> StoredFile {
    if file.tabs.is_empty() {
        file.tabs.push(StoredContent::Start);
    }
    if file.active >= file.tabs.len() {
        file.active = file.tabs.len().saturating_sub(1);
    }
    file
}

/// An empty session with one start tab.
pub(super) fn empty_file() -> StoredFile {
    StoredFile {
        version: super::error::SESSION_VERSION,
        tabs: vec![StoredContent::Start],
        active: 0,
        names: Vec::new(),
    }
}

/// Encodes any value as pretty JSON with a trailing newline.
fn encode_json<T: Serialize>(value: &T) -> Result<Vec<u8>, super::error::RestoreSessionError> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|source| super::error::RestoreSessionError::Encode { source })?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Encodes the session JSON with a trailing newline.
pub(super) fn encode_session(
    file: &StoredFile,
) -> Result<Vec<u8>, super::error::RestoreSessionError> {
    encode_json(file)
}
