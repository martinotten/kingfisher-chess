//! Filter and sort columns derived from the tag list.

use kingfisher_domain::game_tree::{Outcome, Tag};

use super::describe_game::StoredColumns;

/// Extracts every filter column from `tags`.
///
/// Duplicate tags stay in the tag blob; the filter columns use the first
/// occurrence, matching the parser's treatment of FEN and Result tags.
pub(crate) fn extract(
    tags: &[Tag],
    start_is_standard: bool,
    fen: &str,
    outcome: Outcome,
) -> StoredColumns {
    let mut columns = StoredColumns {
        white: None,
        white_rating: None,
        white_title: None,
        black: None,
        black_rating: None,
        black_title: None,
        event: None,
        site: None,
        round: None,
        date: None,
        date_key: 0,
        time_control: None,
        start_fen: (!start_is_standard).then(|| fen.to_owned()),
        outcome,
    };
    let mut seen = SeenRatings::default();
    for tag in tags {
        if apply_rating(&tag.name, &tag.value, &mut seen, &mut columns) {
            continue;
        }
        apply_text(&tag.name, &tag.value, &mut columns);
    }
    columns.date_key = columns.date.as_deref().map_or(0, date_key);
    columns
}

#[derive(Default)]
struct SeenRatings {
    white: bool,
    black: bool,
}

fn apply_rating(
    name: &str,
    value: &str,
    seen: &mut SeenRatings,
    columns: &mut StoredColumns,
) -> bool {
    match name {
        "WhiteElo" if !seen.white => {
            seen.white = true;
            columns.white_rating = parse_rating(value);
            true
        }
        "BlackElo" if !seen.black => {
            seen.black = true;
            columns.black_rating = parse_rating(value);
            true
        }
        _ => false,
    }
}

fn apply_text(name: &str, value: &str, columns: &mut StoredColumns) {
    let slot = match name {
        "White" => &mut columns.white,
        "WhiteTitle" => &mut columns.white_title,
        "Black" => &mut columns.black,
        "BlackTitle" => &mut columns.black_title,
        "Event" => &mut columns.event,
        "Site" => &mut columns.site,
        "Round" => &mut columns.round,
        "Date" => &mut columns.date,
        "TimeControl" => &mut columns.time_control,
        _ => return,
    };
    if slot.is_none() {
        *slot = Some(value.to_owned());
    }
}

fn parse_rating(value: &str) -> Option<i32> {
    value
        .trim()
        .parse::<i32>()
        .ok()
        .filter(|rating| *rating > 0)
}

/// Turns `YYYY.MM.DD`, `YYYY-MM-DD` and partial dates into a number that
/// sorts by known year, month and day; unknown parts count as zero.
fn date_key(date: &str) -> i32 {
    let mut parts = date
        .trim()
        .split(['.', '-'])
        .filter(|part| !part.is_empty());
    let year = parts
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .filter(|year| (1..=9999).contains(year))
        .unwrap_or(0);
    let month = parts
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .filter(|month| *month <= 12)
        .unwrap_or(0);
    let day = parts
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .filter(|day| *day <= 31)
        .unwrap_or(0);
    i32::try_from(year * 10_000 + month * 100 + day).unwrap_or(0)
}
