//! Local calendar date for new game PGN tags.

/// Returns today's local calendar date as `YYYY.MM.DD`.
pub fn local_today() -> String {
    let now = jiff::Zoned::now();
    format_date(now.date())
}

fn format_date(date: jiff::civil::Date) -> String {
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

    #[test]
    fn local_today_reads_a_valid_calendar_date() {
        let today = local_today();
        let parts: Vec<&str> = today.split('.').collect();
        assert_eq!(parts.len(), 3, "{today}");
        assert!(parts.iter().all(|part| part.len() == 2 || part.len() == 4));
        assert!(today.chars().all(|ch| ch.is_ascii_digit() || ch == '.'));
    }
}
