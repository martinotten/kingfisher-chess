//! Incremental game downloads and complete-game buffering.

use std::sync::{Arc, Mutex, MutexGuard};

use jiff::civil::{Date, Time};

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

use super::build_urls::{chess_com_archives_url, lichess_games_url};
use super::error::AccountError;
use super::parse_account::DownloadedGame;
use super::port::{
    AccountHttp, ArchiveRequest, ArchivesRequest, DownloadCursor, LichessGamesRequest, PgnSink,
};
use super::resume_download::{
    ResumeFilter, filter_archives, game_id_from_url, parse_date, parse_time, tag_value,
    timestamp_millis,
};
use super::{AccountSession, DownloadOptions, DownloadReport, map_signed_out};

/// Maximum bytes buffered for one game before failing.
pub(crate) const MAX_GAME_BYTES: usize = 16 * 1024 * 1024;

/// Buffers complete PGN games, writes them to the sink and checkpoints them.
pub(crate) struct TrackingSink {
    inner: Arc<dyn PgnSink>,
    state: Mutex<TrackState>,
    resume: Mutex<ResumeFilter>,
}

struct TrackState {
    line: Vec<u8>,
    buffer: Vec<u8>,
    seen_event: bool,
    date: Option<Date>,
    time: Option<Time>,
    game_id: Option<String>,
    last: Option<DownloadCursor>,
    games: usize,
    bytes: u64,
    limit: usize,
}

struct CompletedGame {
    bytes: Vec<u8>,
    cursor: Option<DownloadCursor>,
}

impl TrackingSink {
    pub(crate) fn new(inner: Arc<dyn PgnSink>, since: Option<DownloadCursor>) -> Self {
        Self::with_limit(inner, since, MAX_GAME_BYTES)
    }

    pub(crate) fn with_limit(
        inner: Arc<dyn PgnSink>,
        since: Option<DownloadCursor>,
        limit: usize,
    ) -> Self {
        Self {
            inner,
            state: Mutex::new(TrackState {
                line: Vec::new(),
                buffer: Vec::new(),
                seen_event: false,
                date: None,
                time: None,
                game_id: None,
                last: None,
                games: 0,
                bytes: 0,
                limit,
            }),
            resume: Mutex::new(ResumeFilter::new(since)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, TrackState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn lock_resume(&self) -> MutexGuard<'_, ResumeFilter> {
        match self.resume.lock() {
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
        self.lock().last.clone()
    }

    pub(crate) fn finish(&self) -> Result<(), AccountError> {
        let completed = {
            let mut state = self.lock();
            let mut completed = Vec::new();
            state.finish_stream(&mut completed)?;
            completed
        };
        self.deliver(completed)
    }

    fn deliver(&self, completed: Vec<CompletedGame>) -> Result<(), AccountError> {
        for game in completed {
            if let Some(cursor) = &game.cursor
                && !self.lock_resume().should_write(cursor)
            {
                continue;
            }
            self.inner.write(&game.bytes)?;
            if let Some(cursor) = &game.cursor {
                self.inner.checkpoint(cursor.clone())?;
            }
            let mut state = self.lock();
            if let Some(cursor) = game.cursor {
                state.last = Some(cursor);
            }
            state.games += 1;
            state.bytes = state.bytes.saturating_add(game.bytes.len() as u64);
        }
        Ok(())
    }
}

impl PgnSink for TrackingSink {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        let completed = {
            let mut state = self.lock();
            state.feed(chunk)?
        };
        self.deliver(completed)
    }

    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError> {
        self.inner.checkpoint(cursor)
    }
}

impl TrackState {
    fn feed(&mut self, chunk: &[u8]) -> Result<Vec<CompletedGame>, AccountError> {
        let mut completed = Vec::new();
        for &byte in chunk {
            self.line.push(byte);
            if byte == b'\n' {
                let line = std::mem::take(&mut self.line);
                self.process_line(&line, &mut completed)?;
            }
        }
        Ok(completed)
    }

    fn finish_stream(&mut self, completed: &mut Vec<CompletedGame>) -> Result<(), AccountError> {
        if !self.line.is_empty() {
            let line = std::mem::take(&mut self.line);
            self.process_line(&line, completed)?;
        }
        self.flush_game(completed);
        Ok(())
    }

    fn process_line(
        &mut self,
        raw: &[u8],
        completed: &mut Vec<CompletedGame>,
    ) -> Result<(), AccountError> {
        let text = std::str::from_utf8(raw).ok().map(str::trim);
        let is_event = text.is_some_and(|line| line.starts_with("[Event "));
        if is_event {
            if self.seen_event {
                self.flush_game(completed);
            }
            self.seen_event = true;
            self.date = None;
            self.time = None;
            self.game_id = None;
        }
        if self.buffer.len().saturating_add(raw.len()) > self.limit {
            return Err(AccountError::GameTooLarge);
        }
        self.buffer.extend_from_slice(raw);
        if let Some(text) = text {
            self.read_tag(text);
        }
        Ok(())
    }

    fn read_tag(&mut self, text: &str) {
        if let Some(value) = tag_value(text, "[UTCDate \"") {
            self.date = parse_date(value);
        } else if let Some(value) = tag_value(text, "[UTCTime \"") {
            self.time = parse_time(value);
        } else if let Some(value) = tag_value(text, "[GameId \"") {
            if !value.is_empty() {
                self.game_id = Some(value.to_owned());
            }
        } else if let Some(value) = tag_value(text, "[Site \"")
            && self.game_id.is_none()
        {
            self.game_id = game_id_from_url(value);
        }
    }

    fn flush_game(&mut self, completed: &mut Vec<CompletedGame>) {
        if !self.seen_event && self.buffer.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.buffer);
        let cursor = if self.seen_event {
            self.current_cursor()
        } else {
            None
        };
        if !bytes.is_empty() {
            completed.push(CompletedGame { bytes, cursor });
        }
        self.seen_event = false;
        self.date = None;
        self.time = None;
        self.game_id = None;
    }

    fn current_cursor(&self) -> Option<DownloadCursor> {
        let millis = timestamp_millis(self.date?, self.time?)?;
        let mut cursor = DownloadCursor::new(millis);
        if let Some(game_id) = &self.game_id {
            cursor = cursor.with_game_id(game_id.clone());
        }
        Some(cursor)
    }
}

pub(crate) async fn download_lichess(
    http: &dyn AccountHttp,
    session: &AccountSession,
    options: DownloadOptions<'_>,
) -> Result<DownloadReport, AccountError> {
    let since = options.since.clone();
    let url = lichess_games_url(&session.profile.username, since.as_ref(), &options.filter)?;
    let token = session.token.clone().filter(|token| !token.is_empty());
    let tracker = Arc::new(TrackingSink::new(options.sink, since.clone()));
    let target: Arc<dyn PgnSink> = tracker.clone();
    http.stream_lichess_games(
        LichessGamesRequest { url, token },
        options.cancel.clone(),
        target,
    )
    .await
    .map_err(map_signed_out)?;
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
    let since = options.since.clone();
    let cancel = options.cancel;
    let list_url = chess_com_archives_url(&session.profile.username)?;
    let archives = http
        .list_archives(ArchivesRequest { url: list_url }, cancel.clone())
        .await
        .map_err(map_signed_out)?;
    let mut writer = ChessWriter {
        report: DownloadReport {
            provider: session.provider,
            username: session.profile.username.clone(),
            games: 0,
            bytes: 0,
            last_game_at: since.clone(),
        },
        sink: options.sink,
        resume: ResumeFilter::new(since.clone()),
        cancel,
    };
    for archive in filter_archives(archives, since.as_ref()) {
        if cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        let games = http
            .fetch_games(ArchiveRequest { url: archive }, cancel.clone())
            .await
            .map_err(map_signed_out)?;
        writer.write(&games)?;
    }
    Ok(writer.report)
}

struct ChessWriter<'a> {
    report: DownloadReport,
    sink: Arc<dyn PgnSink>,
    resume: ResumeFilter,
    cancel: &'a Cancel,
}

impl ChessWriter<'_> {
    fn write(&mut self, games: &[DownloadedGame]) -> Result<(), AccountError> {
        for game in games {
            if self.cancel.is_cancelled() {
                return Err(RequestError::Cancelled.into());
            }
            let cursor = chess_cursor(game);
            if let Some(cursor) = &cursor
                && !self.resume.should_write(cursor)
            {
                continue;
            }
            let mut chunk = Vec::with_capacity(game.pgn.len() + 2);
            chunk.extend_from_slice(game.pgn.as_bytes());
            chunk.extend_from_slice(b"\n\n");
            self.sink.write(&chunk)?;
            if let Some(cursor) = &cursor {
                self.sink.checkpoint(cursor.clone())?;
                self.report.last_game_at = Some(cursor.clone());
            }
            self.report.games += 1;
            self.report.bytes = self.report.bytes.saturating_add(chunk.len() as u64);
        }
        Ok(())
    }
}

fn chess_cursor(game: &DownloadedGame) -> Option<DownloadCursor> {
    let milliseconds = game.end_time?.saturating_mul(1000);
    let mut cursor = DownloadCursor::new(milliseconds);
    if let Some(game_id) = &game.game_id {
        cursor = cursor.with_game_id(game_id.clone());
    }
    Some(cursor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connect_account::PgnSink;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct Sink {
        writes: Mutex<Vec<Vec<u8>>>,
        checkpoints: Mutex<Vec<DownloadCursor>>,
    }

    impl PgnSink for Sink {
        fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
            self.writes.lock().unwrap().push(chunk.to_vec());
            Ok(())
        }

        fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError> {
            self.checkpoints.lock().unwrap().push(cursor);
            Ok(())
        }
    }

    fn game() -> &'static str {
        "[Event \"A\"]\n[GameId \"one\"]\n[UTCDate \"2024.01.02\"]\n[UTCTime \"03:04:05\"]\n\n1. e4 *\n\n"
    }

    #[test]
    fn exact_game_limit_is_allowed_and_extra_byte_is_rejected() {
        let sink = Arc::new(Sink::default());
        let tracker = TrackingSink::with_limit(sink.clone(), None, game().len());
        tracker.write(game().as_bytes()).unwrap();
        tracker.finish().unwrap();
        assert_eq!(tracker.games(), 1);
        assert_eq!(sink.writes.lock().unwrap().concat(), game().as_bytes());
        let too_small = TrackingSink::with_limit(sink, None, game().len() - 1);
        assert_eq!(
            too_small.write(game().as_bytes()),
            Err(AccountError::GameTooLarge)
        );
    }

    #[test]
    fn a_last_game_without_a_final_newline_is_flushed_and_checkpoints_forward() {
        let sink = Arc::new(Sink::default());
        let tracker = TrackingSink::new(sink.clone(), None);
        let trimmed = game().trim_end_matches('\n');
        tracker.write(trimmed.as_bytes()).unwrap();
        assert!(sink.writes.lock().unwrap().is_empty());
        tracker.finish().unwrap();
        assert_eq!(tracker.games(), 1);
        assert_eq!(sink.writes.lock().unwrap().concat(), trimmed.as_bytes());
        assert_eq!(
            tracker.last_cursor(),
            Some(DownloadCursor::new(1_704_164_645_000).with_game_id("one"))
        );
        PgnSink::checkpoint(&tracker, DownloadCursor::new(5).with_game_id("x")).unwrap();
        assert_eq!(
            sink.checkpoints.lock().unwrap().last().cloned(),
            Some(DownloadCursor::new(5).with_game_id("x"))
        );
    }

    #[test]
    fn cursor_without_game_id_compares_times_and_skips_equal_older_games() {
        let since = DownloadCursor::new(1000);
        let mut filter = ResumeFilter::new(Some(since));
        assert!(!filter.should_write(&DownloadCursor::new(1000)));
        assert!(!filter.should_write(&DownloadCursor::new(999)));
        assert!(filter.should_write(&DownloadCursor::new(1001)));
        assert!(filter.should_write(&DownloadCursor::new(1)));
        let mut empty = ResumeFilter::new(None);
        assert!(empty.should_write(&DownloadCursor::new(0)));
    }

    #[test]
    fn poisoned_tracker_lock_recovers() {
        let tracker = Arc::new(TrackingSink::new(Arc::new(Sink::default()), None));
        let flag = Arc::new(AtomicBool::new(false));
        let inner = Arc::clone(&tracker);
        assert!(
            std::thread::spawn(move || {
                let _guard = inner.state.lock().unwrap();
                panic!("poison state");
            })
            .join()
            .is_err()
        );
        flag.store(true, Ordering::SeqCst);
        assert!(flag.load(Ordering::SeqCst));
        tracker.write(game().as_bytes()).unwrap();
        assert_eq!(tracker.games(), 0);
        let inner_resume = Arc::clone(&tracker);
        assert!(
            std::thread::spawn(move || {
                let _guard = inner_resume.resume.lock().unwrap();
                panic!("poison resume");
            })
            .join()
            .is_err()
        );
        tracker.finish().unwrap();
        assert_eq!(tracker.games(), 1);
    }
}
