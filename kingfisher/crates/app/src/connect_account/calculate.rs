//! Date, time and cursor calculations for game downloads.

use super::port::DownloadCursor;
use super::query::archive_month;

pub(crate) const MILLIS_PER_DAY: i64 = 86_400_000;

pub(crate) fn tag_value<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.strip_prefix(prefix)?.strip_suffix("\"]")
}

pub(crate) fn parse_date(value: &str) -> Option<(i64, u32, u32)> {
    let mut parts = value.split('.');
    let year = parts.next()?.parse::<i64>().ok()?;
    let month = parts.next()?.parse::<u32>().ok()?;
    let day = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || year < 1 || !(1..=12).contains(&month) {
        return None;
    }
    if day == 0 || day > days_in_month(year, month) {
        return None;
    }
    Some((year, month, day))
}

pub(crate) fn parse_time(value: &str) -> Option<(u32, u32, u32)> {
    let mut parts = value.split(':');
    let hour = parts.next()?.parse::<u32>().ok()?;
    let minute = parts.next()?.parse::<u32>().ok()?;
    let second = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((hour, minute, second))
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 31,
    }
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let adjusted = year - i64::from(month <= 2);
    let era = adjusted.div_euclid(400);
    let year_of_era = adjusted.rem_euclid(400);
    let shifted = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

pub(crate) fn timestamp_millis(date: (i64, u32, u32), time: (u32, u32, u32)) -> Option<u64> {
    let days = days_from_civil(date.0, i64::from(date.1), i64::from(date.2));
    let millis = days.checked_mul(MILLIS_PER_DAY)?.checked_add(
        (i64::from(time.0) * 3600 + i64::from(time.1) * 60 + i64::from(time.2)) * 1000,
    )?;
    u64::try_from(millis).ok()
}

pub(crate) fn utc_month(cursor_millis: u64) -> (i64, u32) {
    let days = (cursor_millis / MILLIS_PER_DAY as u64) as i64;
    let (year, month, _) = civil_from_days(days);
    (year, month)
}

pub(crate) fn filter_archives(
    archives: Vec<String>,
    since: Option<&DownloadCursor>,
) -> Vec<String> {
    let (since_year, since_month) = utc_month(since.map(DownloadCursor::milliseconds).unwrap_or(0));
    let threshold = since_year * 12 + i64::from(since_month);
    archives
        .into_iter()
        .filter(|archive| {
            archive_month(archive)
                .is_some_and(|(year, month)| i64::from(year) * 12 + i64::from(month) >= threshold)
        })
        .collect()
}

/// Decides which games are newer than the saved cursor for one ordered stream.
pub(crate) struct ResumeFilter {
    since: Option<DownloadCursor>,
    passed: bool,
}

impl ResumeFilter {
    pub(crate) fn new(since: Option<DownloadCursor>) -> Self {
        let passed = since.is_none();
        Self { since, passed }
    }

    pub(crate) fn should_write(&mut self, cursor: &DownloadCursor) -> bool {
        let Some(since) = self.since.as_ref() else {
            return true;
        };
        if self.passed {
            return true;
        }
        if since.game_id().is_some() && since.game_id() == cursor.game_id() {
            self.passed = true;
            return false;
        }
        if cursor.milliseconds() > since.milliseconds() {
            self.passed = true;
            return true;
        }
        false
    }
}

pub(crate) fn game_id_from_url(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    let segment = url.path_segments()?.rev().find(|part| !part.is_empty())?;
    (!segment.is_empty()).then(|| segment.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::cognitive_complexity,
        reason = "tests assert many date formats in one function"
    )]

    use super::*;

    #[test]
    fn date_parsing_handles_month_lengths_leap_years_and_bad_parts() {
        assert_eq!(parse_date("2024.01.31"), Some((2024, 1, 31)));
        assert_eq!(parse_date("2024.04.30"), Some((2024, 4, 30)));
        assert_eq!(parse_date("2024.02.29"), Some((2024, 2, 29)));
        assert_eq!(parse_date("2000.02.29"), Some((2000, 2, 29)));
        assert_eq!(parse_date("1900.02.29"), None);
        assert_eq!(parse_date("2100.02.29"), None);
        assert_eq!(parse_date("2024.02.30"), None);
        assert_eq!(parse_date("2024.04.31"), None);
        assert_eq!(parse_date("2024.01.00"), None);
        assert_eq!(parse_date("2024.13.01"), None);
        assert_eq!(parse_date("0.01.01"), None);
        assert_eq!(parse_date("-1.01.01"), None);
        assert_eq!(parse_date("2024.01.01.1"), None);
        assert_eq!(parse_date("x.01.01"), None);
        assert_eq!(parse_date("2024.x.01"), None);
        assert_eq!(parse_date("2024.01.x"), None);
        assert_eq!(parse_date("2024.01"), None);
    }

    #[test]
    fn time_parsing_accepts_boundaries_and_rejects_bad_shapes() {
        assert_eq!(parse_time("00:00:00"), Some((0, 0, 0)));
        assert_eq!(parse_time("23:59:59"), Some((23, 59, 59)));
        assert_eq!(parse_time("24:00:00"), None);
        assert_eq!(parse_time("23:60:00"), None);
        assert_eq!(parse_time("23:59:60"), None);
        assert_eq!(parse_time("1:2:3:4"), None);
        assert_eq!(parse_time("x:00:00"), None);
        assert_eq!(parse_time("00:x:00"), None);
        assert_eq!(parse_time("00:00:x"), None);
        assert_eq!(parse_time("00:00"), None);
    }

    #[test]
    fn timestamps_and_civil_days_agree_with_absolute_dates() {
        let dates = [
            (1970, 1, 1, 0),
            (2000, 2, 29, 11_016),
            (2024, 4, 30, 19_843),
            (2024, 12, 31, 20_088),
            (1969, 12, 31, -1),
        ];
        for (year, month, day, expected_days) in dates {
            let days = days_from_civil(i64::from(year), i64::from(month), i64::from(day));
            assert_eq!(days, i64::from(expected_days), "{year}-{month}-{day}");
            assert_eq!(
                civil_from_days(days),
                (i64::from(year), month, day),
                "{year}-{month}-{day}"
            );
        }
        assert_eq!(
            timestamp_millis((2000, 2, 29), (0, 0, 0)),
            Some(951_782_400_000)
        );
        assert_eq!(
            timestamp_millis((2024, 4, 30), (0, 0, 0)),
            Some(1_714_435_200_000)
        );
        assert_eq!(timestamp_millis((1970, 1, 1), (0, 0, 0)), Some(0));
        assert_eq!(
            timestamp_millis((2024, 1, 2), (3, 4, 5)),
            Some(1_704_164_645_000)
        );
        assert_eq!(timestamp_millis((1969, 12, 31), (23, 59, 59)), None);
        assert_eq!(utc_month(0), (1970, 1));
        assert_eq!(utc_month(1_704_067_199_000), (2023, 12));
        assert_eq!(utc_month(1_704_067_200_000), (2024, 1));
        assert_eq!(tag_value("bad", "[Event \""), None);
        assert_eq!(tag_value("[Event \"A\"]", "[Event \""), Some("A"));
        assert_eq!(
            game_id_from_url("https://lichess.org/game/abcdef"),
            Some("abcdef".to_owned())
        );
        assert_eq!(game_id_from_url("not a url"), None);
    }
}
