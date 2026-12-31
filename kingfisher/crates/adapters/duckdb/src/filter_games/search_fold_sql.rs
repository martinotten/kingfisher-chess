//! SQL text folding expressions and stored fold-mode detection.

use std::sync::OnceLock;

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

/// The comparison that finds all of `texts`.
pub(crate) fn fold_mode_of<'a>(texts: impl Iterator<Item = &'a str>) -> FoldMode {
    texts
        .map(fold_mode_for_text)
        .max()
        .unwrap_or(FoldMode::Ascii)
}

/// Reads the stored fold mode, detecting it only for older databases.
pub(crate) fn read_fold_mode(connection: &Connection) -> duckdb::Result<FoldMode> {
    match stored_fold_mode(connection)? {
        Some(mode) => Ok(mode),
        None => detect_fold_mode(connection),
    }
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
    let texts = (0..8).map(|index| row.get::<_, Option<String>>(index));
    let texts = texts.collect::<duckdb::Result<Vec<_>>>()?;
    Ok(fold_mode_of(texts.iter().flatten().map(String::as_str)))
}
