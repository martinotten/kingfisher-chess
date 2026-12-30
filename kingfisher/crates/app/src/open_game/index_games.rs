//! Fast game listing, lossless parsing of one game and its place in a file.

use std::ops::Range;
use std::path::PathBuf;

use kingfisher_domain::game_tree::{GameTree, Outcome};
use kingfisher_domain::parse_pgn::split_games;
use kingfisher_domain::parse_pgn::{ParseNote, parse_game};

use super::error::OpenGameError;
use super::read_file::{FileStamp, FileText};

/// A 128-bit fingerprint of one game's exact source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GameKey(u128);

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
}

/// An indexed PGN file. Listing reads only game headers.
#[derive(Clone, Debug)]
pub struct OpenedFile {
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
    /// Builds an indexed file from decoded text.
    pub(super) fn new(path: PathBuf, file: FileText) -> Self {
        let ranges = split_games(file.text());
        let games = ranges
            .iter()
            .enumerate()
            .map(|(index, range)| summarize_game(file.text(), range, index))
            .collect();
        Self {
            path,
            file,
            ranges,
            games,
        }
    }

    /// Path of the file.
    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    /// The decoded file with its encoding and line ending format.
    pub const fn file(&self) -> &FileText {
        &self.file
    }

    /// Number of games in the file.
    pub fn len(&self) -> usize {
        self.games.len()
    }

    /// Whether the file contains no games.
    pub fn is_empty(&self) -> bool {
        self.games.is_empty()
    }

    /// Header summaries in file order.
    pub fn games(&self) -> &[GameSummary] {
        &self.games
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
    /// Returns [`OpenGameError::GameOutOfRange`] when `index` does not exist.
    pub fn place(&self, index: usize) -> Result<FilePlace, OpenGameError> {
        let range = self
            .ranges
            .get(index)
            .ok_or(OpenGameError::GameOutOfRange {
                index,
                count: self.len(),
            })?;
        let slice = self.file.text().get(range.clone()).unwrap_or("");
        Ok(FilePlace {
            path: self.path.clone(),
            index,
            key: GameKey::of_text(slice),
            stamp: self.file.stamp(),
        })
    }

    /// Parses game `index`.
    ///
    /// # Errors
    ///
    /// Returns [`OpenGameError::GameOutOfRange`] when `index` does not exist.
    pub fn open_game(&self, index: usize) -> Result<OpenedGame, OpenGameError> {
        let place = self.place(index)?;
        let range = self
            .ranges
            .get(index)
            .ok_or(OpenGameError::GameOutOfRange {
                index,
                count: self.len(),
            })?;
        let slice = self.file.text().get(range.clone()).unwrap_or("");
        let mut parsed = parse_game(slice);
        for note in &mut parsed.notes {
            note.offset = note.offset.saturating_add(range.start);
        }
        Ok(OpenedGame {
            index,
            tree: parsed.tree,
            notes: parsed.notes,
            place,
        })
    }
}

fn summarize_game(text: &str, range: &Range<usize>, index: usize) -> GameSummary {
    let slice = text.get(range.clone()).unwrap_or("");
    let mut summary = GameSummary {
        index,
        white: "?".to_owned(),
        black: "?".to_owned(),
        event: "?".to_owned(),
        date: "????.??.??".to_owned(),
        round: "?".to_owned(),
        result: Outcome::Unknown,
    };
    for line in slice.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('%') {
            continue;
        }
        let Some((name, value)) = parse_tag_line(trimmed) else {
            break;
        };
        apply_header(&mut summary, &name, value);
    }
    summary
}

fn apply_header(summary: &mut GameSummary, name: &str, value: String) {
    match name {
        "White" => summary.white = value,
        "Black" => summary.black = value,
        "Event" => summary.event = value,
        "Date" => summary.date = value,
        "Round" => summary.round = value,
        "Result" => summary.result = Outcome::from_token(&value).unwrap_or(Outcome::Unknown),
        _ => {}
    }
}

pub(super) fn parse_tag_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix('[')?.trim_start();
    let name_end = rest
        .find(|ch: char| {
            !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '#' | '=' | ':' | '-'))
        })
        .unwrap_or(rest.len());
    let name = rest.get(..name_end)?;
    if name.is_empty() {
        return None;
    }
    let after_name = rest.get(name_end..)?.trim_start();
    let quoted = after_name.strip_prefix('"')?;
    let (value, tail) = read_tag_value(quoted)?;
    if tail.trim() != "]" {
        return None;
    }
    Some((name.to_owned(), value))
}

fn read_tag_value(quoted: &str) -> Option<(String, &str)> {
    let mut value = String::new();
    let mut escaped = false;
    for (offset, ch) in quoted.char_indices() {
        if escaped {
            value.push(match ch {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some((value, quoted.get(offset + ch.len_utf8()..)?));
        } else {
            value.push(ch);
        }
    }
    None
}
