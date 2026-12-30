//! Typed game filter values and their checks.

use kingfisher_domain::game_tree::Outcome;

use super::error::FilterError;

/// Inclusive rating range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RatingRange {
    /// Lowest accepted rating.
    pub min: u16,
    /// Highest accepted rating.
    pub max: u16,
}

impl RatingRange {
    /// Creates a checked inclusive rating range.
    ///
    /// # Errors
    ///
    /// Returns [`FilterError::InvalidRatingRange`] when `min > max`.
    pub fn new(min: u16, max: u16) -> Result<Self, FilterError> {
        if min > max {
            return Err(FilterError::InvalidRatingRange);
        }
        Ok(Self { min, max })
    }
}

/// Which side a player filter applies to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayerColour {
    /// White.
    White,
    /// Black.
    Black,
    /// Either side.
    #[default]
    Either,
}

/// One player requirement: a name, a rating range, or both on one side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerFilter {
    /// Substring terms, case and accent insensitive, matched in any order.
    pub name: Option<String>,
    /// Side where the player and rating must be found.
    pub colour: PlayerColour,
    /// Optional rating range for that same player.
    pub rating: Option<RatingRange>,
}

/// A calendar date with partial wildcard components.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartialDate {
    /// Year, or `None` when it is unknown.
    pub year: Option<u16>,
    /// Month 1–12, or `None` when unknown.
    pub month: Option<u8>,
    /// Day 1–31, or `None` when unknown.
    pub day: Option<u8>,
}

impl PartialDate {
    /// Parses `YYYY.MM.DD`-like text, where `.` or `-` separates parts and
    /// `?` or `??` marks a wildcard component.
    ///
    /// # Errors
    ///
    /// Returns [`FilterError::InvalidDate`] for malformed or out-of-range dates.
    pub fn parse(text: &str) -> Result<Self, FilterError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(FilterError::InvalidDate(text.to_owned()));
        }
        let parts: Vec<&str> = trimmed.split(['.', '-']).collect();
        if parts.len() > 3 {
            return Err(FilterError::InvalidDate(text.to_owned()));
        }
        let mut values = [None, None, None];
        for (index, part) in parts.iter().enumerate() {
            let slot = values
                .get_mut(index)
                .ok_or_else(|| FilterError::InvalidDate(text.to_owned()))?;
            *slot = parse_date_part(part, index, text)?;
        }
        let date = Self {
            year: values[0].map(|value| value as u16),
            month: values[1].map(|value| value as u8),
            day: values[2].map(|value| value as u8),
        };
        date.validate()?;
        Ok(date)
    }

    /// Checks that the components are individually valid and can form a date.
    ///
    /// # Errors
    ///
    /// Returns [`FilterError::InvalidDate`] for an impossible combination.
    pub fn validate(&self) -> Result<(), FilterError> {
        if self.year == Some(0) || self.year.is_none() && self.month.is_some() {
            return Err(FilterError::InvalidDate("year".to_owned()));
        }
        if self.month.is_some_and(|month| !(1..=12).contains(&month)) {
            return Err(FilterError::InvalidDate("month".to_owned()));
        }
        if self.day.is_some_and(|day| !(1..=31).contains(&day))
            || self.day.is_some() && self.month.is_none()
        {
            return Err(FilterError::InvalidDate("day".to_owned()));
        }
        Ok(())
    }

    /// Earliest and latest possible numeric date key `YYYYMMDD`.
    pub fn bounds(self) -> (i32, i32) {
        let min = i32::from(self.year.unwrap_or(1)) * 10_000
            + i32::from(self.month.unwrap_or(1)) * 100
            + i32::from(self.day.unwrap_or(1));
        let max = i32::from(self.year.unwrap_or(9999)) * 10_000
            + i32::from(self.month.unwrap_or(12)) * 100
            + i32::from(self.day.unwrap_or(31));
        (min, max)
    }
}

fn parse_date_part(part: &str, index: usize, original: &str) -> Result<Option<u32>, FilterError> {
    if part.is_empty() || part.chars().all(|ch| ch == '?') {
        return Ok(None);
    }
    if !part.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(FilterError::InvalidDate(original.to_owned()));
    }
    let value = part
        .parse::<u32>()
        .map_err(|_| FilterError::InvalidDate(original.to_owned()))?;
    let valid = match index {
        0 => (1..=9999).contains(&value),
        1 => (1..=12).contains(&value),
        _ => (1..=31).contains(&value),
    };
    if valid {
        Ok(Some(value))
    } else {
        Err(FilterError::InvalidDate(original.to_owned()))
    }
}

/// Every game constraint, combined with "and".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameFilter {
    /// Player requirements; all must be satisfied.
    pub players: Vec<PlayerFilter>,
    /// Result, including `Outcome::Unknown` for `*`.
    pub result: Option<Outcome>,
    /// Earliest date whose interval overlaps the game's date.
    pub date_from: Option<PartialDate>,
    /// Latest date whose interval overlaps the game's date.
    pub date_to: Option<PartialDate>,
    /// Exact event name.
    pub event: Option<String>,
    /// Exact site name.
    pub site: Option<String>,
    /// Exact time control text.
    pub time_control: Option<String>,
    /// Minimum number of plies.
    pub min_plies: Option<u32>,
    /// Maximum number of plies.
    pub max_plies: Option<u32>,
    /// Free text matched in players, event, site, round, date, time control and stored
    /// movetext. Stored movetext carries comments and notation of games that are more
    /// than a plain main line; plain main-line moves are not text-searchable.
    pub text: Option<String>,
}

/// Validates every filter field.
///
/// # Errors
///
/// Returns the first [`FilterError`] found.
pub fn validate_filter(filter: &GameFilter) -> Result<(), FilterError> {
    validate_lengths(filter)?;
    validate_players(&filter.players)?;
    validate_dates(filter)?;
    for text in [
        &filter.event,
        &filter.site,
        &filter.time_control,
        &filter.text,
    ]
    .into_iter()
    .flatten()
    {
        if text.is_empty() {
            return Err(FilterError::EmptyPlayerName);
        }
    }
    Ok(())
}

fn validate_lengths(filter: &GameFilter) -> Result<(), FilterError> {
    if let (Some(min), Some(max)) = (filter.min_plies, filter.max_plies)
        && min > max
    {
        return Err(FilterError::InvalidLengthRange);
    }
    Ok(())
}

fn validate_players(players: &[PlayerFilter]) -> Result<(), FilterError> {
    for player in players {
        if player.name.is_none() && player.rating.is_none() {
            return Err(FilterError::EmptyPlayerFilter);
        }
        if let Some(name) = &player.name {
            if name.trim().is_empty() {
                return Err(FilterError::EmptyPlayerName);
            }
            if player.rating.is_some_and(|range| range.min > range.max) {
                return Err(FilterError::InvalidRatingRange);
            }
        }
        if let Some(range) = player.rating
            && range.min > range.max
        {
            return Err(FilterError::InvalidRatingRange);
        }
    }
    Ok(())
}

fn validate_dates(filter: &GameFilter) -> Result<(), FilterError> {
    if let Some(date) = filter.date_from {
        date.validate()?;
    }
    if let Some(date) = filter.date_to {
        date.validate()?;
    }
    if let (Some(from), Some(to)) = (filter.date_from, filter.date_to) {
        let (from_min, _) = from.bounds();
        let (_, to_max) = to.bounds();
        if from_min > to_max {
            return Err(FilterError::InvalidDateRange);
        }
    }
    Ok(())
}
