//! Reuses unchanged open handles between search pages.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use super::super::error::OpenError;
use super::{Database, FileStamp, OpenOutcome, lock, open_database, outcome_for};

type SearchCache = Mutex<Vec<(std::path::PathBuf, FileStamp, Database)>>;

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(FileStamp {
        len: metadata.len(),
        modified,
    })
}

fn search_cache() -> &'static SearchCache {
    static CACHE: OnceLock<SearchCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

/// Opens a database for a search, reusing an unchanged recently opened handle.
pub(crate) fn open_database_for_search(path: &Path) -> Result<OpenOutcome, OpenError> {
    let canonical = fs::canonicalize(path).ok();
    let stamp = file_stamp(path);
    if let (Some(canonical), Some(stamp)) = (&canonical, stamp) {
        let entries = lock(search_cache());
        if let Some((_, cached_stamp, database)) = entries
            .iter()
            .find(|(cached_path, _, _)| cached_path == canonical)
            && *cached_stamp == stamp
        {
            return Ok(outcome_for(Arc::clone(&database.inner)));
        }
    }
    if let Some(canonical) = &canonical {
        lock(search_cache()).retain(|(cached_path, _, _)| cached_path != canonical);
    }
    let outcome = open_database(path)?;
    if let (Some(canonical), Some(stamp)) = (canonical, file_stamp(path)) {
        const KEEP: usize = 8;
        let mut entries = lock(search_cache());
        entries.retain(|(cached_path, _, _)| cached_path != &canonical);
        entries.insert(0, (canonical, stamp, outcome.database().clone()));
        entries.truncate(KEEP);
    }
    Ok(outcome)
}
