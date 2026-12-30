//! Incremental game downloads and PGN progress tracking.

use std::sync::{Arc, Mutex, MutexGuard};

use crate::run_jobs::Cancel;

use super::error::AccountError;
use super::port::{
    AccountHttp, ArchiveRequest, ArchivesRequest, DownloadCursor, LichessGamesRequest, PgnSink,
};
use super::query::{archive_month, chess_com_archives_url, lichess_games_url};
use super::{AccountSession, DownloadOptions, DownloadReport};

const SECONDS_PER_DAY: i64 = 86_400;

/// Splits a PGN stream into complete games so their end time can be saved.
pub(crate) struct TrackingSink {
    inner: Arc<dyn PgnSink>,
    state: Mutex<TrackState>,
}

#[derive(Default)]
struct TrackState {
    line: Vec<u8>,
    seen_event: bool,
    date: Option<(i64, u32, u32)>,
    time: Option<(u32, u32, u32)>,
    current: Option<DownloadCursor>,
    last: Option<DownloadCursor>,
    games: usize,
    bytes: u64,
}

impl TrackingSink {
    pub(crate) fn new(inner: Arc<dyn PgnSink>) -> Self {
        Self {
            inner,
            state: Mutex::new(TrackState::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, TrackState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    pub(crate) fn games(&self) -> usize {
        self.lock().games
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.lock().bytes
    }

    pub(crate) fn last_cursor(&self) -> Option<DownloadCursor> {
        self.lock().last
    }

    pub(crate) fn finish(&self) -> Result<(), AccountError> {
        let cursors = {
            let mut state = self.lock();
            let mut cursors = Vec::new();
            state.finish_event(&mut cursors);
            cursors
        };
        self.checkpoint_all(cursors)
    }

    fn checkpoint_all(&self, cursors: Vec<DownloadCursor>) -> Result<(), AccountError> {
        for cursor in cursors {
            self.inner.checkpoint(cursor)?;
        }
        Ok(())
    }
}

impl PgnSink for TrackingSink {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        self.inner.write(chunk)?;
        let cursors = {
            let mut state = self.lock();
            state.bytes = state.bytes.saturating_add(chunk.len() as u64);
            state.feed(chunk)
        };
        self.checkpoint_all(cursors)
    }

    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError> {
        self.inner.checkpoint(cursor)
    }
}

impl TrackState {
    fn feed(&mut self, chunk: &[u8]) -> Vec<DownloadCursor> {
        let mut cursors = Vec::new();
        for &byte in chunk {
            if byte == b'\n' {
                let line = std::mem::take(&mut self.line);
                self.process_line(&line, &mut cursors);
            } else if byte != b'\r' {
                self.line.push(byte);
            }
        }
        cursors
    }

    fn process_line(&mut self, line: &[u8], cursors: &mut Vec<DownloadCursor>) {
        let Ok(text) = std::str::from_utf8(line) else {
            return;
        };
        let text = text.trim();
        if text.starts_with("[Event ") {
            self.finish_event(cursors);
            self.seen_event = true;
        } else if let Some(value) = tag_value(text, "[UTCDate \"") {
            self.date = parse_date(value);
            self.update_cursor();
        } else if let Some(value) = tag_value(text, "[UTCTime \"") {
            self.time = parse_time(value);
            self.update_cursor();
        }
    }

    fn finish_event(&mut self, cursors: &mut Vec<DownloadCursor>) {
        if !self.seen_event {
            return;
        }
        self.games += 1;
        if let Some(cursor) = self.current.take() {
            self.last = Some(cursor);
            cursors.push(cursor);
        }
        self.seen_event = false;
        self.date = None;
        self.time = None;
    }

    fn update_cursor(&mut self) {
        let Some(date) = self.date else {
            return;
        };
        let Some(time) = self.time else {
            return;
        };
        self.current = timestamp(date, time).map(DownloadCursor::new);
    }
}

fn tag_value<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.strip_prefix(prefix)?.strip_suffix("\"]")
}

fn parse_date(value: &str) -> Option<(i64, u32, u32)> {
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

fn parse_time(value: &str) -> Option<(u32, u32, u32)> {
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

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let adjusted = year - i64::from(month <= 2);
    let era = adjusted.div_euclid(400);
    let year_of_era = adjusted.rem_euclid(400);
    let shifted = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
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

fn timestamp(date: (i64, u32, u32), time: (u32, u32, u32)) -> Option<u64> {
    let days = days_from_civil(date.0, i64::from(date.1), i64::from(date.2));
    let seconds = days
        .checked_mul(SECONDS_PER_DAY)?
        .checked_add(i64::from(time.0) * 3600 + i64::from(time.1) * 60 + i64::from(time.2))?;
    u64::try_from(seconds).ok()
}

fn utc_month(cursor: DownloadCursor) -> (i64, u32) {
    let days = (cursor.seconds() / SECONDS_PER_DAY as u64) as i64;
    let (year, month, _) = civil_from_days(days);
    (year, month)
}

fn filter_archives(archives: Vec<String>, since: Option<DownloadCursor>) -> Vec<String> {
    let (since_year, since_month) = utc_month(since.unwrap_or(DownloadCursor::new(0)));
    let threshold = since_year * 12 + i64::from(since_month);
    archives
        .into_iter()
        .filter(|archive| {
            archive_month(archive)
                .is_some_and(|(year, month)| i64::from(year) * 12 + i64::from(month) >= threshold)
        })
        .collect()
}

pub(crate) async fn download_lichess(
    http: &dyn AccountHttp,
    session: &AccountSession,
    options: DownloadOptions<'_>,
) -> Result<DownloadReport, AccountError> {
    let since = options.since;
    let url = lichess_games_url(&session.profile.username, since)?;
    let token = session.token.clone().filter(|token| !token.is_empty());
    let tracker = Arc::new(TrackingSink::new(options.sink));
    let target: Arc<dyn PgnSink> = tracker.clone();
    http.stream_lichess_games(
        LichessGamesRequest { url, token },
        options.cancel.clone(),
        target,
    )
    .await?;
    tracker.finish()?;
    Ok(DownloadReport {
        provider: session.provider,
        username: session.profile.username.clone(),
        games: tracker.games(),
        bytes: tracker.bytes(),
        last_game_at: tracker.last_cursor().or(since),
    })
}

pub(crate) async fn download_chess_com(
    http: &dyn AccountHttp,
    session: &AccountSession,
    options: DownloadOptions<'_>,
) -> Result<DownloadReport, AccountError> {
    let since = options.since;
    let cancel = options.cancel;
    let list_url = chess_com_archives_url(&session.profile.username)?;
    let archives = http
        .list_archives(ArchivesRequest { url: list_url }, cancel.clone())
        .await?;
    let mut report = DownloadReport {
        provider: session.provider,
        username: session.profile.username.clone(),
        games: 0,
        bytes: 0,
        last_game_at: since,
    };
    for archive in filter_archives(archives, since) {
        if cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        let games = http
            .fetch_games(ArchiveRequest { url: archive }, cancel.clone())
            .await?;
        write_games(&games, &options.sink, &mut report, cancel)?;
    }
    Ok(report)
}

fn write_games(
    games: &[super::parse::DownloadedGame],
    sink: &Arc<dyn PgnSink>,
    report: &mut DownloadReport,
    cancel: &Cancel,
) -> Result<(), AccountError> {
    for game in games {
        if cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        sink.write(game.pgn.as_bytes())?;
        if cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        sink.write(b"\n\n")?;
        if cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        report.games += 1;
        report.bytes = report.bytes.saturating_add(game.pgn.len() as u64 + 2);
        if let Some(seconds) = game.end_time {
            let cursor = DownloadCursor::new(seconds);
            if report.last_game_at.is_none_or(|last| cursor > last) {
                report.last_game_at = Some(cursor);
            }
            sink.checkpoint(cursor)?;
        }
    }
    Ok(())
}
