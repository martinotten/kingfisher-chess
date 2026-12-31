//! Counts the games of a file without holding all of it in memory.

use std::io::{self, BufRead, Read as _};

use kingfisher_domain::parse_pgn::split_games;

use super::{BrowseError, EntryPath, FileShelf};
use crate::run_jobs::Cancel;

/// Text read before the games in it are counted.
const CHUNK_BYTES: u64 = 4_000_000;

/// Counts the games of the file at `path`, as many as opening it would list.
///
/// # Errors
///
/// Returns a [`BrowseError`] when the file cannot be read or `cancel` was asked for.
pub fn count_games(
    shelf: &dyn FileShelf,
    path: &EntryPath,
    cancel: &Cancel,
) -> Result<u64, BrowseError> {
    shelf.count_games(path, &|reader| count_in_chunks(reader, CHUNK_BYTES, cancel))
}

fn count_in_chunks(mut reader: &mut dyn BufRead, size: u64, cancel: &Cancel) -> io::Result<u64> {
    let mut total = 0;
    let mut pending = String::new();
    let mut bytes = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err(io::Error::other("no longer needed"));
        }
        bytes.clear();
        (&mut reader).take(size).read_to_end(&mut bytes)?;
        // Lines stay whole, and with them the characters.
        reader.read_until(b'\n', &mut bytes)?;
        pending.push_str(&String::from_utf8_lossy(&bytes));
        let games = split_games(&pending);
        if bytes.is_empty() {
            return Ok(total + games.len() as u64);
        }
        // The last game may go on in the next chunk.
        if let Some(last) = games.last() {
            total += games.len() as u64 - 1;
            pending.drain(..last.start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAMES: &str = "\u{feff}[White \"J\u{f6}rg\"]\n\n1. e4 {a\n\nb} e5 *\n\n[White \"B\"]\n\n1. d4 1-0\n\n1. c4 *\n";

    fn count(text: &[u8], size: u64) -> u64 {
        count_in_chunks(&mut io::Cursor::new(text), size, &Cancel::new()).unwrap()
    }

    #[test]
    fn every_chunk_size_finds_the_games_that_opening_the_file_lists() {
        let listed = split_games(GAMES).len() as u64;
        assert_eq!(listed, 3);
        for size in [1, 7, 20, 40, 60, 1_000] {
            assert_eq!(count(GAMES.as_bytes(), size), listed, "{size}");
        }
        assert_eq!(count(b"", 10), 0);
        assert_eq!(count(b"\n\n", 1), 0);
    }

    #[test]
    fn another_text_encoding_does_not_stop_the_count() {
        assert_eq!(count(b"[White \"J\xf6rg\"]\n\n1. e4 *\n", 5), 1);
    }

    #[test]
    fn a_count_that_is_no_longer_needed_stops() {
        let cancel = Cancel::new();
        cancel.cancel();
        let mut reader = io::Cursor::new(GAMES);
        assert!(count_in_chunks(&mut reader, 10, &cancel).is_err());
        assert_eq!(reader.position(), 0);
    }
}
