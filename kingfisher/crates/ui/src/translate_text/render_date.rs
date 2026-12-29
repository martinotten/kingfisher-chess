//! Date formatting for English and German.

use super::Language;

/// A validated calendar date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateParts {
    /// The year.
    pub year: i32,
    /// The month from 1 to 12.
    pub month: u8,
    /// The day from 1 to 31.
    pub day: u8,
}

/// A date outside the supported ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DateError {
    /// The month is not between 1 and 12.
    InvalidMonth,
    /// The day is not between 1 and 31.
    InvalidDay,
}

impl core::fmt::Display for DateError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidMonth => write!(f, "month must be between 1 and 12"),
            Self::InvalidDay => write!(f, "day must be between 1 and 31"),
        }
    }
}

impl std::error::Error for DateError {}

impl DateParts {
    /// Creates a date if month and day are in range.
    ///
    /// # Errors
    ///
    /// Returns [`DateError::InvalidMonth`] or [`DateError::InvalidDay`] for out-of-range values.
    pub fn new(year: i32, month: u8, day: u8) -> Result<Self, DateError> {
        if !(1..=12).contains(&month) {
            return Err(DateError::InvalidMonth);
        }
        if !(1..=31).contains(&day) {
            return Err(DateError::InvalidDay);
        }
        Ok(Self { year, month, day })
    }
}

fn month_name(language: Language, month: u8) -> &'static str {
    match month {
        1 => crate::translate_text::tr!(language, "date.month.1"),
        2 => crate::translate_text::tr!(language, "date.month.2"),
        3 => crate::translate_text::tr!(language, "date.month.3"),
        4 => crate::translate_text::tr!(language, "date.month.4"),
        5 => crate::translate_text::tr!(language, "date.month.5"),
        6 => crate::translate_text::tr!(language, "date.month.6"),
        7 => crate::translate_text::tr!(language, "date.month.7"),
        8 => crate::translate_text::tr!(language, "date.month.8"),
        9 => crate::translate_text::tr!(language, "date.month.9"),
        10 => crate::translate_text::tr!(language, "date.month.10"),
        11 => crate::translate_text::tr!(language, "date.month.11"),
        12 => crate::translate_text::tr!(language, "date.month.12"),
        _ => "",
    }
}

/// Formats a date as English `December 29, 2026` or German `29. Dezember 2026`.
pub fn format_date(language: Language, date: DateParts) -> String {
    let month = month_name(language, date.month);
    match language {
        Language::English => format!("{} {}, {}", month, date.day, date.year),
        Language::German => format!("{}. {} {}", date.day, month, date.year),
    }
}
