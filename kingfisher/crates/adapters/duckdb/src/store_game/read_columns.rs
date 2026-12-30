//! Filter and sort columns derived from the tag list.

use kingfisher_domain::game_tree::Tag;

/// Values extracted from tags for the dedicated filter columns.
pub(crate) struct Columns {
    pub(crate) white: Option<String>,
    pub(crate) white_rating: Option<i32>,
    pub(crate) white_title: Option<String>,
    pub(crate) black: Option<String>,
    pub(crate) black_rating: Option<i32>,
    pub(crate) black_title: Option<String>,
    pub(crate) event: Option<String>,
    pub(crate) site: Option<String>,
    pub(crate) round: Option<String>,
    pub(crate) date: Option<String>,
    pub(crate) date_key: i32,
    pub(crate) time_control: Option<String>,
    pub(crate) start_fen: Option<String>,
}

/// Extracts every filter column from `tags`.
///
/// Duplicate tags stay in the tag blob; the filter columns use the first
/// occurrence, matching the parser's treatment of FEN and Result tags.
pub(crate) fn extract(tags: &[Tag], start_is_standard: bool, fen: &str) -> Columns {
    let date = value(tags, "Date");
    Columns {
        white: value(tags, "White"),
        white_rating: rating(tags, "WhiteElo"),
        white_title: value(tags, "WhiteTitle"),
        black: value(tags, "Black"),
        black_rating: rating(tags, "BlackElo"),
        black_title: value(tags, "BlackTitle"),
        event: value(tags, "Event"),
        site: value(tags, "Site"),
        round: value(tags, "Round"),
        date_key: date.as_deref().map_or(0, date_key),
        date,
        time_control: value(tags, "TimeControl"),
        start_fen: (!start_is_standard).then(|| fen.to_owned()),
    }
}

fn value(tags: &[Tag], name: &str) -> Option<String> {
    tags.iter()
        .find(|tag| tag.name == name)
        .map(|tag| tag.value.clone())
}

fn rating(tags: &[Tag], name: &str) -> Option<i32> {
    let raw = tags.iter().find(|tag| tag.name == name)?;
    raw.value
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
