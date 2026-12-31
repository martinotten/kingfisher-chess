//! Access closures and events for the puzzle solving view.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::App;
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleSnapshot};

/// Something the puzzle view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SolvePuzzlesEvent {
    /// The user asked to import a puzzle list.
    ImportList,
    /// The user asked to choose a puzzle database file.
    ChooseDatabase,
    /// The user asked to open the current puzzle's game in a game tab.
    OpenGame {
        /// Position and solution as a PGN game.
        pgn: String,
    },
}

/// One snapshot plus any game the action asks to open.
pub struct PuzzleUpdate {
    /// The updated snapshot.
    pub snapshot: Arc<PuzzleSnapshot>,
    /// PGN produced by the analyse action, when one is requested.
    pub open_game: Option<String>,
}

pub(crate) type PuzzleReader = Rc<dyn Fn(&App) -> Option<Arc<PuzzleSnapshot>>>;
pub(crate) type PuzzleClock = Rc<dyn Fn(&App) -> Duration>;
pub(crate) type PuzzleUpdater =
    Rc<dyn Fn(&mut App, PuzzleAction, Duration) -> Option<PuzzleUpdate>>;

/// The read, clock and update closures that connect the view to its owner.
#[derive(Clone)]
pub struct PuzzleAccess {
    read: PuzzleReader,
    now: PuzzleClock,
    update: PuzzleUpdater,
}

impl PuzzleAccess {
    /// Creates an access from a reader, monotonic clock and updater.
    pub fn new(
        read: impl Fn(&App) -> Option<Arc<PuzzleSnapshot>> + 'static,
        now: impl Fn(&App) -> Duration + 'static,
        update: impl Fn(&mut App, PuzzleAction, Duration) -> Option<PuzzleUpdate> + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            now: Rc::new(now),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current snapshot, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<Arc<PuzzleSnapshot>> {
        (self.read)(cx)
    }

    /// The owner's monotonic clock.
    pub fn now(&self, cx: &App) -> Duration {
        (self.now)(cx)
    }

    /// Applies one action and returns the new snapshot and any game to open,
    /// or `None` when the tab is gone.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: PuzzleAction,
        now: Duration,
    ) -> Option<PuzzleUpdate> {
        (self.update)(cx, action, now)
    }
}
