//! Reading a PGN file, choosing a game, pasted input and recent files.
//!
//! Listing a large collection reads only tag headers; movetext is parsed only
//! for the game the user opens. Files are decoded as UTF-8 (with or without a
//! byte order mark) and otherwise as Windows-1252; UTF-16 byte order marks are
//! recognised and refused so a later save cannot silently rewrite a file in a
//! different layout.

mod decode_text;
mod error;
mod index_games;
mod open_file;
mod open_pasted;
mod parse_launch;
mod port;
mod read_file;
mod remember_recent;
#[cfg(test)]
mod tests;

pub use decode_text::{LineEnding, TextEncoding, encode_text};
pub use error::OpenGameError;
pub use index_games::{FilePlace, GameKey, GameSummary, OpenedFile, OpenedGame};
pub use open_file::open_file;
pub use open_pasted::{PastedGame, open_pasted};
pub use parse_launch::{
    CommandLine, clean_canonical_path, filter_dropped, parse_command_line, parse_command_line_for,
    parse_file_url_for,
};
pub use port::{FileBytes, GameFileReader};
pub use read_file::{FileStamp, FileText};
pub use remember_recent::{RECENT_KEY, RECENT_LIMIT, RecentEntry, RecentFiles};

/// Converts all line endings in `text` to `ending`.
pub fn normalize_line_endings(text: &str, ending: LineEnding) -> String {
    decode_text::convert_line_endings(text, ending)
}
