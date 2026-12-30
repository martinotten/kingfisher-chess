//! Locating a game inside a decoded PGN file and keeping its place.
//!
//! A game is found again by its content fingerprint, not only by its number,
//! so unrelated edits elsewhere in the file do not lose it. A file keeps its
//! encoding, byte order mark and line endings so an in-place save can change
//! only the bytes of the edited game.

mod error;
mod find_place;
mod list_games;
mod read_file;
mod read_text;
mod store_path;
#[cfg(test)]
mod tests;

pub use error::LocateGameError;
pub(crate) use find_place::{Located, locate_game, replacement_key};
pub use list_games::{FilePlace, GameKey, GameSummary, OpenedFile, OpenedGame};
pub use read_file::{FileStamp, FileText};
pub use read_text::{LineEnding, TextEncoding, encode_text, normalize_line_endings};
pub(crate) use store_path::{deserialize_path, deserialize_paths, serialize_path, serialize_paths};
