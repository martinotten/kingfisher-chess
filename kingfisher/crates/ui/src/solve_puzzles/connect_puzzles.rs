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

/// Closure that reads the puzzle tab snapshot.
pub(crate) type PuzzleReader = Rc<dyn Fn(&App) -> Option<Arc<PuzzleSnapshot>>>;

/// Closure that applies one action at `now` and returns the new snapshot.
pub(crate) type PuzzleUpdater =
    Rc<dyn Fn(&mut App, PuzzleAction, Duration) -> Option<Arc<PuzzleSnapshot>>>;

/// The read and update closures that connect the view to its owner.
pub struct PuzzleAccess {
    read: PuzzleReader,
    update: PuzzleUpdater,
}

impl PuzzleAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<Arc<PuzzleSnapshot>> + 'static,
        update: impl Fn(&mut App, PuzzleAction, Duration) -> Option<Arc<PuzzleSnapshot>> + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current snapshot, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<Arc<PuzzleSnapshot>> {
        (self.read)(cx)
    }

    /// Applies one action and returns the new snapshot.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: PuzzleAction,
        now: Duration,
    ) -> Option<Arc<PuzzleSnapshot>> {
        (self.update)(cx, action, now)
    }
}
