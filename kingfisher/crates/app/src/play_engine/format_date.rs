//! Calendar date formatting for new game PGN tags.

/// Formats a calendar date as `YYYY.MM.DD`.
pub fn format_date(date: jiff::civil::Date) -> String {
    format!("{:04}.{:02}.{:02}", date.year(), date.month(), date.day())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_is_formatted_with_leading_zeroes() {
        let date = jiff::civil::date(2026, 1, 5);
        assert_eq!(format_date(date), "2026.01.05");
    }
}
