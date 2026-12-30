//! Opening a repertoire with its stored progress and saving it back.

use std::path::{Path, PathBuf};

use kingfisher_domain::schedule_review::Timestamp;
use shakmaty::Color;

use super::error::PracticeError;
use super::play_session::{PracticeSession, SessionOptions};
use super::port::{PracticeNotice, PracticeStore};
use super::read_repertoire::{PositionKey, Repertoire};
use super::schedule_progress::RepertoireProgress;

/// A repertoire loaded with its stored progress and any storage notice.
#[derive(Clone, Debug)]
pub struct OpenedRepertoire {
    /// Parsed repertoire.
    pub repertoire: Repertoire,
    /// Progress synchronised with the current cards.
    pub progress: RepertoireProgress,
    /// Notice about an unreadable or newer progress file.
    pub notice: Option<PracticeNotice>,
    path: PathBuf,
    pgn: String,
}

impl OpenedRepertoire {
    /// Reads `path`, parses the PGN for `color`, loads and synchronises progress.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError`] when the PGN or progress file cannot be read.
    pub fn open(
        path: &Path,
        color: Color,
        store: &dyn PracticeStore,
        now: Timestamp,
    ) -> Result<Self, PracticeError> {
        let pgn = store.read_repertoire(path)?;
        let repertoire = Repertoire::from_pgn(&pgn, color);
        let keys: Vec<PositionKey> = repertoire
            .cards()
            .iter()
            .map(|card| card.key.clone())
            .collect();
        let load = store.load_progress(path, &pgn, &keys)?;
        let mut progress = load.progress;
        progress.sync(repertoire.cards(), now);
        Ok(Self {
            repertoire,
            progress,
            notice: load.notice,
            path: path.to_path_buf(),
            pgn,
        })
    }

    /// The path the repertoire was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The PGN text the repertoire was parsed from.
    pub fn pgn(&self) -> &str {
        &self.pgn
    }

    /// Starts a session with a copy of the opened repertoire and progress.
    pub fn start_session(
        &self,
        options: SessionOptions,
        now: Timestamp,
    ) -> PracticeSession {
        PracticeSession::start(
            self.repertoire.clone(),
            self.progress.clone(),
            options,
            now,
        )
    }

    /// Stores `progress` for this repertoire under its path.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError`] when encoding or writing fails.
    pub fn save_progress(
        &self,
        store: &dyn PracticeStore,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        store.save_progress(&self.path, &self.pgn, progress)
    }
}
