//! SQL text folding expressions and stored fold-mode detection.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use duckdb::Connection;
use kingfisher_app::filter_games::{FoldMode, SPECIAL_REPLACEMENTS, fold_mode_for_text};

pub(crate) fn normalized_sql(expression: &str, fold: FoldMode) -> String {
    match fold {
        FoldMode::Ascii => format!("lower(coalesce({expression}, ''))"),
        FoldMode::Strip => format!("strip_accents(lower(coalesce({expression}, '')))"),
        FoldMode::Full => full_fold_sql(expression),
    }
}

fn full_fold_sql(expression: &str) -> String {
    let lowered = format!("lower(coalesce({expression}, ''))");
    format!(
        "array_to_string(list_transform(string_split({lowered}, ''), \
         lambda c: {}), '')",
        full_fold_case()
    )
}

fn full_fold_case() -> &'static str {
    static CASE: OnceLock<String> = OnceLock::new();
    CASE.get_or_init(build_full_fold_case)
}

fn build_full_fold_case() -> String {
    let mut core = "strip_accents(c)".to_owned();
    for (from, to) in SPECIAL_REPLACEMENTS {
        core = format!("replace({core}, '{from}', '{to}')");
    }
    format!(
        "CASE WHEN unicode(c) < 128 THEN c \
         WHEN unicode(c) BETWEEN 768 AND 879 THEN '' \
         WHEN unicode(c) BETWEEN 128 AND 591 THEN {core} ELSE c END"
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FoldCacheKey {
    path: PathBuf,
    cutoff: u32,
    len: u64,
    modified: u64,
}

fn fold_cache() -> &'static Mutex<HashMap<FoldCacheKey, FoldMode>> {
    static CACHE: OnceLock<Mutex<HashMap<FoldCacheKey, FoldMode>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_cache() -> MutexGuard<'static, HashMap<FoldCacheKey, FoldMode>> {
    fold_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn parse_fold_mode(value: &str) -> Option<FoldMode> {
    match value.trim() {
        "ascii" => Some(FoldMode::Ascii),
        "strip" => Some(FoldMode::Strip),
        "full" => Some(FoldMode::Full),
        _ => None,
    }
}

pub(crate) fn fold_mode_name(mode: FoldMode) -> &'static str {
    match mode {
        FoldMode::Ascii => "ascii",
        FoldMode::Strip => "strip",
        FoldMode::Full => "full",
    }
}

fn fold_cache_key(path: &Path, cutoff: u32) -> FoldCacheKey {
    let metadata = std::fs::metadata(path).ok();
    let len = metadata.as_ref().map_or(0, std::fs::Metadata::len);
    let modified = metadata
        .and_then(|value| value.modified().ok())
        .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |value| {
            u64::try_from(value.as_nanos()).unwrap_or(u64::MAX)
        });
    FoldCacheKey {
        path: path.to_path_buf(),
        cutoff,
        len,
        modified,
    }
}

/// Reads the stored fold mode or detects and caches it for an older database.
pub(crate) fn read_fold_mode(
    connection: &Connection,
    path: &Path,
    cutoff: u32,
) -> duckdb::Result<FoldMode> {
    let key = fold_cache_key(path, cutoff);
    if let Some(mode) = lock_cache().get(&key).copied() {
        return Ok(mode);
    }
    let mode = match stored_fold_mode(connection)? {
        Some(mode) => mode,
        None => detect_fold_mode(connection)?,
    };
    lock_cache().insert(key, mode);
    Ok(mode)
}

fn stored_fold_mode(connection: &Connection) -> duckdb::Result<Option<FoldMode>> {
    let stored: Option<String> = connection
        .query_row(
            "SELECT value FROM db_info WHERE name = 'search_fold' LIMIT 1;",
            [],
            |row| row.get(0),
        )
        .ok()
        .flatten();
    Ok(stored.as_deref().and_then(parse_fold_mode))
}

fn detect_fold_mode(connection: &Connection) -> duckdb::Result<FoldMode> {
    let mut statement = connection.prepare(
        "SELECT white, black, event, site, round, date, time_control, movetext \
         FROM games \
         WHERE length(coalesce(white, '')) != strlen(coalesce(white, '')) \
            OR length(coalesce(black, '')) != strlen(coalesce(black, '')) \
            OR length(coalesce(event, '')) != strlen(coalesce(event, '')) \
            OR length(coalesce(site, '')) != strlen(coalesce(site, '')) \
            OR length(coalesce(round, '')) != strlen(coalesce(round, '')) \
            OR length(coalesce(date, '')) != strlen(coalesce(date, '')) \
            OR length(coalesce(time_control, '')) != strlen(coalesce(time_control, '')) \
            OR length(coalesce(movetext, '')) != strlen(coalesce(movetext, ''));",
    )?;
    let mut rows = statement.query([])?;
    let mut mode = FoldMode::Ascii;
    while let Some(row) = rows.next()? {
        mode = mode.max(row_fold_mode(row)?);
        if mode == FoldMode::Full {
            return Ok(mode);
        }
    }
    Ok(mode)
}

fn row_fold_mode(row: &duckdb::Row<'_>) -> duckdb::Result<FoldMode> {
    let mut mode = FoldMode::Ascii;
    for index in 0..8 {
        let value: Option<String> = row.get(index)?;
        let Some(text) = value else {
            continue;
        };
        mode = mode.max(fold_mode_for_text(&text));
        if mode == FoldMode::Full {
            return Ok(mode);
        }
    }
    Ok(mode)
}
