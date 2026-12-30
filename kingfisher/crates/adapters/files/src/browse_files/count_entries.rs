//! Cached, streaming game counting for one PGN file at a time.

use std::fs::File;
use std::io::BufReader;

use kingfisher_app::browse_files::{BrowseError, EntryPath, GameCounter};

use super::resolve_entry::{cached_count, locate_file, map_io_error, store_count};
use super::{CountStamp, DiskShelf};

const BUFFER_SIZE: usize = 65_536;

/// Counts games by streaming the file and caches the result by size and time.
pub(super) fn count_games(
    shelf: &DiskShelf,
    path: &EntryPath,
    count: GameCounter,
) -> Result<u64, BrowseError> {
    let (absolute, metadata) = locate_file(shelf, path)?;
    let stamp = CountStamp {
        size: metadata.len(),
        modified: metadata.modified().ok(),
    };
    if let Some(cached) = cached_count(shelf, &absolute, stamp) {
        return Ok(cached);
    }
    let file = File::open(&absolute).map_err(map_io_error)?;
    let mut reader = BufReader::with_capacity(BUFFER_SIZE, file);
    let total = count(&mut reader).map_err(map_io_error)?;
    store_count(shelf, &absolute, stamp, total);
    Ok(total)
}
