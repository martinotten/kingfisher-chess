//! Clock formatting, low-time marking and the next visible digit change.

use super::error::SetupProblem;
use super::run_clock::Millis;

/// Below this remaining time the clock counts as low.
pub(super) const LOW_TIME: Millis = Millis(20_000);

/// One side's clock as the game view shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockFace {
    /// Remaining time in milliseconds.
    pub remaining: Millis,
    /// Formatted remaining time.
    pub text: String,
    /// Whether the remaining time is low.
    pub low: bool,
    /// Whether this side's clock is running.
    pub active: bool,
}

/// Formats remaining time as `MM:SS`, `H:MM:SS`, or `MM:SS.t` below one minute.
pub(super) fn format_clock(remaining: Millis) -> String {
    let total_seconds = remaining.0 / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if remaining.0 < 60_000 {
        let tenths = (remaining.0 % 1000) / 100;
        format!("{minutes:02}:{seconds:02}.{tenths}")
    } else if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Builds the face of a clock at the given remaining time.
pub(super) fn clock_face(remaining: Millis, active: bool) -> ClockFace {
    ClockFace {
        remaining,
        text: format_clock(remaining),
        low: remaining < LOW_TIME,
        active,
    }
}

/// Time until the displayed digits change or the running flag falls.
pub(super) fn next_clock_change(remaining: Millis) -> Millis {
    if remaining.0 == 0 {
        return Millis(0);
    }
    let step = if remaining.0 < 60_000 { 100 } else { 1000 };
    let delta = (remaining.0 % step) + 1;
    Millis(delta.min(remaining.0))
}

/// Parses decimal seconds into milliseconds, with at most three decimal places.
pub(super) fn parse_seconds(text: &str) -> Result<Millis, SetupProblem> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return Err(SetupProblem::NotANumber);
    }
    let (whole_text, fraction_text) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (trimmed, None),
    };
    if whole_text.is_empty() || !whole_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SetupProblem::NotANumber);
    }
    let fraction = match fraction_text {
        None => 0_u64,
        Some(fraction) => parse_fraction(fraction)?,
    };
    let whole: u64 = whole_text
        .parse()
        .map_err(|_| SetupProblem::NumberTooLarge)?;
    whole
        .checked_mul(1000)
        .and_then(|millis| millis.checked_add(fraction))
        .map(Millis)
        .ok_or(SetupProblem::NumberTooLarge)
}

fn parse_fraction(text: &str) -> Result<u64, SetupProblem> {
    if text.is_empty() || text.len() > 3 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SetupProblem::NotANumber);
    }
    let mut millis = text.parse::<u64>().map_err(|_| SetupProblem::NotANumber)?;
    for _ in text.len()..3 {
        millis *= 10;
    }
    Ok(millis)
}

/// Formats milliseconds as decimal seconds without trailing zeros.
pub(super) fn format_seconds(millis: Millis) -> String {
    let whole = millis.0 / 1000;
    let fraction = millis.0 % 1000;
    if fraction == 0 {
        return whole.to_string();
    }
    let fraction = format!("{fraction:03}");
    format!("{whole}.{}", fraction.trim_end_matches('0'))
}

/// Parses decimal minutes into milliseconds, with up to five decimal places.
pub(super) fn parse_minutes(text: &str) -> Result<Millis, SetupProblem> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return Err(SetupProblem::NotANumber);
    }
    let (whole_text, fraction_text) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (trimmed, None),
    };
    if whole_text.is_empty() || !whole_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SetupProblem::NotANumber);
    }
    let fraction = match fraction_text {
        None => 0_u128,
        Some(fraction) => parse_minute_fraction(fraction)?,
    };
    let whole: u128 = whole_text
        .parse()
        .map_err(|_| SetupProblem::NumberTooLarge)?;
    let millis = whole
        .checked_mul(60_000)
        .and_then(|value| value.checked_add(fraction))
        .ok_or(SetupProblem::NumberTooLarge)?;
    u64::try_from(millis)
        .map(Millis)
        .map_err(|_| SetupProblem::NumberTooLarge)
}

fn parse_minute_fraction(text: &str) -> Result<u128, SetupProblem> {
    if text.is_empty() || text.len() > 5 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SetupProblem::NotANumber);
    }
    let value: u128 = text.parse().map_err(|_| SetupProblem::NotANumber)?;
    let denominator = 10_u128.pow(text.len() as u32);
    let scaled = value
        .checked_mul(60_000)
        .ok_or(SetupProblem::NumberTooLarge)?;
    Ok((scaled + denominator / 2) / denominator)
}

/// Formats milliseconds as decimal minutes without trailing zeros.
pub(super) fn format_minutes(millis: Millis) -> String {
    let whole = millis.0 / 60_000;
    let remainder = millis.0 % 60_000;
    if remainder == 0 {
        return whole.to_string();
    }
    let scaled = (u128::from(remainder) * 100_000 + 30_000) / 60_000;
    let fraction = format!("{scaled:05}");
    format!("{whole}.{}", fraction.trim_end_matches('0'))
}
