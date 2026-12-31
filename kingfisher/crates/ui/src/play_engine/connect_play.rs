//! Access closures and events of the play view.

use std::rc::Rc;

use gpui::App;
use kingfisher_app::play_engine::{PlayError, PlaySnapshot};

pub use kingfisher_app::play_engine::PlayAction;

/// Events the play view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayEvent {
    /// Open the finished game for analysis.
    OpenAnalysis,
    /// The user asked to install an engine.
    InstallEngine,
    /// A move appeared in the move list.
    MovePlayed {
        /// Standard algebraic notation of the move.
        san: String,
    },
    /// A new game started.
    GameStarted,
    /// A game reached its result.
    GameEnded,
}

type PlayReader = Rc<dyn Fn(&App) -> Option<PlaySnapshot>>;
type PlayUpdater = Rc<dyn Fn(&mut App, &PlayAction) -> Result<Option<PlaySnapshot>, PlayError>>;

/// The read and update closures that connect the play view to its owner.
pub struct PlayAccess {
    read: PlayReader,
    update: PlayUpdater,
}

impl PlayAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<PlaySnapshot> + 'static,
        update: impl Fn(&mut App, &PlayAction) -> Result<Option<PlaySnapshot>, PlayError> + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current snapshot, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<PlaySnapshot> {
        (self.read)(cx)
    }

    /// Applies an action to the tab and returns its new snapshot.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: &PlayAction,
    ) -> Result<Option<PlaySnapshot>, PlayError> {
        (self.update)(cx, action)
    }
}
