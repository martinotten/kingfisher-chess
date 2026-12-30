//! Date parsing and cursor rules for incremental game downloads.

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::Offset;

use super::build_urls::archive_month;
use super::port::DownloadCursor;

pub(crate) fn tag_value<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.strip_prefix(prefix)?.strip_suffix("\"]")
}

pub(crate) fn parse_date(value: &str) -> Option<Date> {
    let mut parts = value.split('.');
    let year = parts.next()?.parse::<i16>().ok()?;
    let month = parts.next()?.parse::<i8>().ok()?;
    let day = parts.next()?.parse::<i8>().ok()?;
    if parts.next().is_some() || year < 1 {
        return None;
    }
    Date::new(year, month, day).ok()
}

pub(crate) fn parse_time(value: &str) -> Option<Time> {
    let mut parts = value.split(':');
    let hour = parts.next()?.parse::<i8>().ok()?;
    let minute = parts.next()?.parse::<i8>().ok()?;
    let second = parts.next()?.parse::<i8>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Time::new(hour, minute, second, 0).ok()
}

pub(crate) fn timestamp_millis(date: Date, time: Time) -> Option<u64> {
    let datetime = date.at(time.hour(), time.minute(), time.second(), 0);
    let stamp = Offset::UTC.to_timestamp(datetime).ok()?;
    u64::try_from(stamp.as_millisecond()).ok()
}

pub(crate) fn utc_month(cursor_millis: u64) -> (i64, u32) {
    let stamp = i64::try_from(cursor_millis)
        .ok()
        .and_then(|millis| Timestamp::from_millisecond(millis).ok());
    let Some(stamp) = stamp else {
        return (1970, 1);
    };
    let date = Offset::UTC.to_datetime(stamp).date();
    (i64::from(date.year()), date.month().unsigned_abs().into())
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
        clippy::excessive_nesting,
        reason = "tests assert many date formats in one function"
    )]

    use super::*;

    fn date(year: i16, month: i8, day: i8) -> Option<Date> {
        Date::new(year, month, day).ok()
    }

    fn time(hour: i8, minute: i8, second: i8) -> Option<Time> {
        Time::new(hour, minute, second, 0).ok()
    }

    #[test]
    fn date_parsing_uses_calendar_validation_for_months_and_leap_years() {
        assert_eq!(parse_date("2024.01.31"), date(2024, 1, 31));
        assert_eq!(parse_date("2024.04.30"), date(2024, 4, 30));
        assert_eq!(parse_date("2024.02.29"), date(2024, 2, 29));
        assert_eq!(parse_date("2000.02.29"), date(2000, 2, 29));
        assert_eq!(parse_date("1900.02.29"), None);
        assert_eq!(parse_date("2100.02.29"), None);
        assert_eq!(parse_date("2024.02.30"), None);
        assert_eq!(parse_date("2024.04.31"), None);
        assert_eq!(parse_date("2024.01.00"), None);
        assert_eq!(parse_date("2024.13.01"), None);
        assert_eq!(parse_date("0.01.01"), None);
        assert_eq!(parse_date("1.01.01"), date(1, 1, 1));
        assert_eq!(parse_date("-1.01.01"), None);
        assert_eq!(parse_date("2024.01.01.1"), None);
        assert_eq!(parse_date("x.01.01"), None);
        assert_eq!(parse_date("2024.x.01"), None);
        assert_eq!(parse_date("2024.01.x"), None);
        assert_eq!(parse_date("2024.01"), None);
    }

    #[test]
    fn every_month_length_is_checked_by_the_calendar() {
        let days = [
            (1, 31),
            (2, 28),
            (3, 31),
            (4, 30),
            (5, 31),
            (6, 30),
            (7, 31),
            (8, 31),
            (9, 30),
            (10, 31),
            (11, 30),
            (12, 31),
        ];
        for (month, last) in days {
            assert!(parse_date(&format!("2023.{month:02}.{last:02}")).is_some());
            assert_eq!(
                parse_date(&format!("2023.{month:02}.{:02}", last + 1)),
                None
            );
        }
    }

    #[test]
    fn time_parsing_accepts_boundaries_and_rejects_bad_shapes() {
        assert_eq!(parse_time("00:00:00"), time(0, 0, 0));
        assert_eq!(parse_time("23:59:59"), time(23, 59, 59));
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
    fn timestamps_and_utc_months_use_jiff_calendar_conversions() {
        assert_eq!(
            timestamp_millis(date(1970, 1, 1).unwrap(), time(0, 0, 0).unwrap()),
            Some(0)
        );
        assert_eq!(
            timestamp_millis(date(2000, 2, 29).unwrap(), time(0, 0, 0).unwrap()),
            Some(951_782_400_000)
        );
        assert_eq!(
            timestamp_millis(date(2024, 1, 2).unwrap(), time(3, 4, 5).unwrap()),
            Some(1_704_164_645_000)
        );
        assert_eq!(
            timestamp_millis(date(2024, 4, 30).unwrap(), time(0, 0, 0).unwrap()),
            Some(1_714_435_200_000)
        );
        assert_eq!(utc_month(0), (1970, 1));
        assert_eq!(utc_month(1_704_067_199_000), (2023, 12));
        assert_eq!(utc_month(1_704_067_200_000), (2024, 1));
        assert_eq!(utc_month(u64::MAX), (1970, 1));
        assert_eq!(tag_value("bad", "[Event \""), None);
        assert_eq!(tag_value("[Event \"A\"]", "[Event \""), Some("A"));
        assert_eq!(
            game_id_from_url("https://lichess.org/game/abcdef"),
            Some("abcdef".to_owned())
        );
        assert_eq!(game_id_from_url("not a url"), None);
    }

    #[test]
    fn resume_filter_matches_id_first_then_newer_times() {
        let mut filter = ResumeFilter::new(Some(DownloadCursor::new(1000).with_game_id("old")));
        assert!(!filter.should_write(&DownloadCursor::new(1000).with_game_id("other")));
        assert!(!filter.should_write(&DownloadCursor::new(900).with_game_id("old")));
        assert!(filter.should_write(&DownloadCursor::new(1000).with_game_id("new")));
        let mut newer = ResumeFilter::new(Some(DownloadCursor::new(1000).with_game_id("missing")));
        assert!(newer.should_write(&DownloadCursor::new(1001).with_game_id("new")));
        let mut without_id = ResumeFilter::new(Some(DownloadCursor::new(1000)));
        assert!(!without_id.should_write(&DownloadCursor::new(1000)));
        assert!(!without_id.should_write(&DownloadCursor::new(999)));
        assert!(without_id.should_write(&DownloadCursor::new(1001)));
        let mut none = ResumeFilter::new(None);
        assert!(none.should_write(&DownloadCursor::new(0)));
    }
}
