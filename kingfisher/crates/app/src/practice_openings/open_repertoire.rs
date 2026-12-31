//! Opening a repertoire with its stored progress and saving it back.

use std::path::{Path, PathBuf};

use kingfisher_domain::parse_pgn::read_tags;
use shakmaty::Color;

use super::error::PracticeError;
use super::play_session::{PracticeSession, SessionOptions};
use super::port::{PracticeNotice, PracticeStore, RepertoireRef};
use super::read_repertoire::{PositionKey, Repertoire};
use super::schedule_progress::{PracticeTime, RepertoireProgress};

/// The side a repertoire is written for: the one shown at the bottom of its
/// first game, White when the file does not say.
fn trained_color(pgn: &str) -> Color {
    let black = read_tags(pgn)
        .iter()
        .any(|tag| tag.name == "Orientation" && tag.value.eq_ignore_ascii_case("black"));
    if black { Color::Black } else { Color::White }
}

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
    /// Without a colour the file decides, see [`trained_color`].
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError`] when the PGN or progress file cannot be read.
    pub fn open(
        path: &Path,
        color: impl Into<Option<Color>>,
        store: &dyn PracticeStore,
        time: PracticeTime,
    ) -> Result<Self, PracticeError> {
        let pgn = store.read_repertoire(path)?;
        let color = color.into().unwrap_or_else(|| trained_color(&pgn));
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

    /// Whether both train the same side of the same text.
    pub(super) fn has_same_moves(&self, other: &Self) -> bool {
        self.pgn == other.pgn && self.repertoire.color() == other.repertoire.color()
    }

    /// The path the repertoire was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Points to the same repertoire after its file was renamed.
    pub(super) fn set_path(&mut self, path: PathBuf) {
        self.path = path;
    }

    /// The PGN text the repertoire was parsed from.
    pub fn pgn(&self) -> &str {
        &self.pgn
    }

    /// Starts a session with a copy of the opened repertoire and progress.
    pub fn start_session(&self, options: SessionOptions, time: PracticeTime) -> PracticeSession {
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
