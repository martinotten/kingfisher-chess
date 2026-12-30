//! Access closures, actions and leaving events of the play view.

use std::rc::Rc;

use gpui::App;
use kingfisher_app::play_engine::{EngineFailureChoice, PlayError, PlaySnapshot, SetupEdit};
use shakmaty::uci::UciMove;
use shakmaty::{Color, Move};

/// Events the play view reports to its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayEvent {
    /// Open the finished game for analysis.
    OpenAnalysis,
    /// The user asked to install an engine.
    InstallEngine,
}

/// One change the play view asks its owner to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayAction {
    /// Edit the setup form.
    EditSetup(SetupEdit),
    /// Start the prepared game.
    StartGame,
    /// Play a person's move.
    PlayMove(Move),
    /// Queue a premove for the side not to move.
    QueuePremove(UciMove),
    /// Remove the queued premove.
    CancelPremove,
    /// Take back the last move.
    TakeBack,
    /// Resign for the given side.
    Resign(Color),
    /// Abort the game.
    Abort,
    /// Decide after an engine failure.
    ResolveFailure(EngineFailureChoice),
    /// Let the running clock reach the current time.
    Tick,
    /// Flip the board.
    Flip,
    /// Start a rematch with the same settings.
    PlayAgain,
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
