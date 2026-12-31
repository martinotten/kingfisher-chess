//! Counting the games of a download while they are written.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::error::AccountError;
use super::port::{DownloadCursor, PgnSink};

/// What arrived so far; it stays usable when the download breaks off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Received {
    /// Complete games.
    pub games: usize,
    /// The last of them, when the server told its time.
    pub until: Option<DownloadCursor>,
}

/// Passes games on to another sink and tells `on_game` how many there are.
pub struct CountedGames {
    target: Arc<dyn PgnSink>,
    received: Mutex<Received>,
    on_game: Box<dyn Fn(usize) + Send + Sync>,
}

impl CountedGames {
    /// Counts what goes to `target`.
    pub fn new(target: Arc<dyn PgnSink>, on_game: impl Fn(usize) + Send + Sync + 'static) -> Self {
        Self {
            target,
            received: Mutex::default(),
            on_game: Box::new(on_game),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Received> {
        self.received.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What arrived so far.
    pub fn received(&self) -> Received {
        self.lock().clone()
    }
}

impl PgnSink for CountedGames {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        self.target.write(chunk)?;
        let games = {
            let mut received = self.lock();
            received.games += 1;
            received.games
        };
        (self.on_game)(games);
        Ok(())
    }

    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError> {
        self.target.checkpoint(cursor.clone())?;
        self.lock().until = Some(cursor);
        Ok(())
    }
}
