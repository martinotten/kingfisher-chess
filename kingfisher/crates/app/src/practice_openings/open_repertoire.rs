//! Opening a repertoire with its stored progress and saving it back.

use std::path::{Path, PathBuf};

use shakmaty::Color;

use super::error::PracticeError;
use super::play_session::{PracticeSession, SessionOptions};
use super::port::{PracticeNotice, PracticeStore, RepertoireRef};
use super::read_repertoire::{PositionKey, Repertoire};
use super::schedule_progress::{PracticeTime, RepertoireProgress};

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
    store_progress: bool,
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
        time: impl Into<PracticeTime>,
    ) -> Result<Self, PracticeError> {
        let time = time.into();
        let pgn = store.read_repertoire(path)?;
        let repertoire = Repertoire::from_pgn(&pgn, color);
        let keys: Vec<PositionKey> = repertoire
            .cards()
            .iter()
            .map(|card| card.key.clone())
            .collect();
        let reference = RepertoireRef {
            path,
            pgn: &pgn,
            color,
        };
        let load = store.load_progress(reference, &keys)?;
        let store_progress = load.is_writable();
        let mut progress = load.progress;
        progress.sync(repertoire.cards(), time);
        Ok(Self {
            repertoire,
            progress,
            notice: load.notice,
            path: path.to_path_buf(),
            pgn,
            store_progress,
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
        time: impl Into<PracticeTime>,
    ) -> PracticeSession {
        PracticeSession::start(
            self.repertoire.clone(),
            self.progress.clone(),
            options,
            time,
        )
    }

    /// Stores `progress` for this repertoire, unless the stored file belongs
    /// to a newer version and must stay untouched.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError`] when encoding or writing fails.
    pub fn save_progress(
        &self,
        store: &dyn PracticeStore,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        if !self.store_progress {
            return Ok(());
        }
        let reference = RepertoireRef {
            path: &self.path,
            pgn: &self.pgn,
            color: self.repertoire.color(),
        };
        store.save_progress(reference, progress)
    }
}
