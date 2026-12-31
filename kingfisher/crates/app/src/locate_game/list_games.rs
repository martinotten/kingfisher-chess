//! Fast game listing, lossless parsing of one game and its place in a file.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use kingfisher_domain::game_tree::{GameTree, Outcome, Tag};
use kingfisher_domain::parse_pgn::{ParseNote, parse_game, read_tags, split_games};

use super::error::LocateGameError;
use super::read_file::{FileStamp, FileText};

/// A 128-bit fingerprint of one game's exact source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(into = "[u64; 2]", from = "[u64; 2]")]
pub struct GameKey(u128);

impl From<GameKey> for [u64; 2] {
    fn from(key: GameKey) -> Self {
        [key.0 as u64, (key.0 >> 64) as u64]
    }
}

impl From<[u64; 2]> for GameKey {
    fn from(parts: [u64; 2]) -> Self {
        Self(u128::from(parts[0]) | (u128::from(parts[1]) << 64))
    }
}

impl GameKey {
    /// Computes the fingerprint of a game slice.
    pub fn of_text(text: &str) -> Self {
        const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
        const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
        let mut hash = OFFSET;
        for byte in text.as_bytes() {
            hash ^= u128::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        Self(hash)
    }

    /// Whether `text` has this fingerprint.
    pub fn matches(self, text: &str) -> bool {
        self == Self::of_text(text)
    }
}

/// The place of one game inside a PGN file.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FilePlace {
    /// Path of the file.
    #[serde(
        serialize_with = "crate::locate_game::serialize_path",
        deserialize_with = "crate::locate_game::deserialize_path"
    )]
    pub path: PathBuf,
    /// Zero-based game index at the time the file was read.
    pub index: usize,
    /// Fingerprint of the game's source text, used to find it again after
    /// other games in the file changed.
    pub key: GameKey,
    /// Identity of the whole file when it was read or last saved.
    pub stamp: FileStamp,
}

/// Header fields shown in a game list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSummary {
    /// Zero-based game index.
    pub index: usize,
    /// White player name or `?`.
    pub white: String,
    /// Black player name or `?`.
    pub black: String,
    /// Event name or `?`.
    pub event: String,
    /// Date text or `????.??.??`.
    pub date: String,
    /// Round text or `?`.
    pub round: String,
    /// Result from the headers.
    pub result: Outcome,
}

impl GameSummary {
    /// A compact label such as `3. Müller – Schmidt`.
    pub fn label(&self) -> String {
        format!(
            "{}. {} – {}",
            self.index.saturating_add(1),
            self.white,
            self.black
        )
    }

    /// Reads the summary of game `index` from its tags.
    pub fn of_tags(index: usize, tags: &[Tag]) -> Self {
        let mut summary = Self::empty(index);
        for tag in tags {
            apply_header(&mut summary, &tag.name, &tag.value);
        }
        summary
    }

    fn empty(index: usize) -> Self {
        Self {
            index,
            white: "?".to_owned(),
            black: "?".to_owned(),
            event: "?".to_owned(),
            date: "????.??.??".to_owned(),
            round: "?".to_owned(),
            result: Outcome::Unknown,
        }
    }
}

/// An indexed PGN file. Listing reads only game headers.
///
/// Clones share one decoded text and index, so opening many tabs of the same
/// file never copies its text.
#[derive(Clone, Debug)]
pub struct OpenedFile {
    inner: Arc<OpenedFileInner>,
}

#[derive(Debug)]
struct OpenedFileInner {
    path: PathBuf,
    file: FileText,
    ranges: Vec<Range<usize>>,
    games: Vec<GameSummary>,
}

/// One parsed game from a file.
#[derive(Clone, Debug)]
pub struct OpenedGame {
    /// Zero-based index in the file.
    pub index: usize,
    /// Parsed tree.
    pub tree: GameTree,
    /// Places in the source that could not be understood.
    pub notes: Vec<ParseNote>,
    /// Place of the game in its file for saving and session restore.
    pub place: FilePlace,
}

impl OpenedFile {
    /// Builds an indexed file from decoded text. A file without games is one
    /// new game at that path so the user can fill it.
    pub fn from_file_text(path: PathBuf, file: FileText) -> Self {
        let ranges = split_games(file.text());
        let games = if ranges.is_empty() {
            vec![GameSummary::empty(0)]
        } else {
            ranges
                .iter()
                .enumerate()
                .map(|(index, range)| summarize_game(file.text(), range, index))
                .collect()
        };
        Self {
            inner: Arc::new(OpenedFileInner {
                path,
                file,
                ranges,
                games,
            }),
        }
    }

    /// Path of the file.
    pub fn path(&self) -> &PathBuf {
        &self.inner.path
    }

    /// The decoded file with its encoding and line ending format.
    pub fn file(&self) -> &FileText {
        &self.inner.file
    }

    /// Number of games in the file.
    pub fn len(&self) -> usize {
        self.inner.games.len()
    }

    /// Whether the file contains no games.
    pub fn is_empty(&self) -> bool {
        self.inner.games.is_empty()
    }

    /// Header summaries in file order.
    pub fn games(&self) -> &[GameSummary] {
        &self.inner.games
    }

    /// The game index after `current`, if any.
    pub fn next_index(&self, current: usize) -> Option<usize> {
        let next = current.checked_add(1)?;
        (next < self.len()).then_some(next)
    }

    /// The game index before `current`, if any.
    pub fn previous_index(&self, current: usize) -> Option<usize> {
        let previous = current.checked_sub(1)?;
        (current < self.len()).then_some(previous)
    }

    /// Place of `index` in the file, with its content fingerprint.
    ///
    /// # Errors
    ///
    /// Returns [`LocateGameError::GameOutOfRange`] when `index` does not exist.
    pub fn place(&self, index: usize) -> Result<FilePlace, LocateGameError> {
        if self.inner.ranges.is_empty() {
            return self.empty_place(index);
        }
        let range = self
            .inner
            .ranges
            .get(index)
            .ok_or(LocateGameError::GameOutOfRange {
                index,
                count: self.len(),
            })?;
        let slice = self.inner.file.text().get(range.clone()).unwrap_or("");
        Ok(FilePlace {
            path: self.inner.path.clone(),
            index,
            key: GameKey::of_text(slice),
            stamp: self.inner.file.stamp(),
        })
    }

    fn empty_place(&self, index: usize) -> Result<FilePlace, LocateGameError> {
        if index != 0 {
            return Err(LocateGameError::GameOutOfRange {
                index,
                count: self.len(),
            });
        }
        Ok(FilePlace {
            path: self.inner.path.clone(),
            index: 0,
            key: GameKey::of_text(""),
            stamp: self.inner.file.stamp(),
        })
    }

    /// Parses game `index`.
    ///
    /// # Errors
    ///
    /// Returns [`LocateGameError::GameOutOfRange`] when `index` does not exist.
    pub fn open_game(&self, index: usize) -> Result<OpenedGame, LocateGameError> {
        let place = self.place(index)?;
        let range = self.inner.ranges.get(index);
        let slice = range
            .and_then(|range| self.inner.file.text().get(range.clone()))
            .unwrap_or("");
        let mut parsed = parse_game(slice);
        if let Some(range) = range {
            for note in &mut parsed.notes {
                note.offset = note.offset.saturating_add(range.start);
            }
        }
        Ok(OpenedGame {
            index,
            tree: parsed.tree,
            notes: parsed.notes,
            place,
        })
    }
}

pub(super) fn summarize_game(text: &str, range: &Range<usize>, index: usize) -> GameSummary {
    let slice = text.get(range.clone()).unwrap_or("");
    GameSummary::of_tags(index, &read_tags(slice))
}

fn apply_header(summary: &mut GameSummary, name: &str, value: &str) {
    // An empty value says as little as a missing one.
    if value.trim().is_empty() {
        return;
    }
    let text = value.to_owned();
    match name {
        "White" => summary.white = text,
        "Black" => summary.black = text,
        "Event" => summary.event = text,
        "Date" => summary.date = text,
        "Round" => summary.round = text,
        "Result" => summary.result = Outcome::from_token(value).unwrap_or(Outcome::Unknown),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_name_is_shown_like_a_missing_one() {
        let tag = |name: &str, value: &str| Tag {
            name: name.to_owned(),
            value: value.to_owned(),
        };
        let summary = GameSummary::of_tags(1, &[tag("White", " "), tag("Black", "Jo")]);
        assert_eq!(summary.label(), "2. ? – Jo");
    }
}
