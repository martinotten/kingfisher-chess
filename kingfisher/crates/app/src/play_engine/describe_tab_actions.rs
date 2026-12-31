//! Actions, effects and results passed between a play tab and its composer.

use shakmaty::Move;
use shakmaty::uci::UciMove;

use kingfisher_domain::game_tree::GameTree;

use super::describe_form::SetupEdit;
use super::describe_game::EngineFailureChoice;
use super::describe_setup::GameSetup;
use super::describe_snapshot::PlaySessionId;
use super::port::{PlayEventStream, PlaySession};
use super::remember_settings::PlaySettings;
use crate::run_jobs::Cancel;

/// One change the play view asks the tab to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayAction {
    /// Edit the setup form.
    EditSetup(SetupEdit),
    /// Start the prepared game.
    StartGame,
    /// Cancel a running start job.
    CancelStart,
    /// Play a person's move.
    PlayMove(Move),
    /// Queue a premove for the side not to move.
    QueuePremove(UciMove),
    /// Remove the queued premove.
    CancelPremove,
    /// Take back the last move.
    TakeBack,
    /// Resign for the side that resigns from the board.
    Resign,
    /// Abort the game.
    Abort,
    /// Offer a draw to the other person.
    OfferDraw,
    /// Accept the pending draw offer.
    AcceptDraw,
    /// Claim a threefold or fifty-move draw.
    ClaimDraw,
    /// Decide after an engine failure.
    ResolveFailure(EngineFailureChoice),
    /// Let the running clock reach the current time.
    Tick,
    /// Flip the board.
    Flip,
    /// Start a rematch with the same settings.
    PlayAgain,
    /// Hand the finished game over to a normal game tab and return to setup.
    Analyse,
}

/// A start request the composer runs as a job.
pub struct PlayStart {
    /// Session the started game belongs to.
    pub session: PlaySessionId,
    /// Validated setup for the new game.
    pub setup: GameSetup,
    /// Cancellation signal passed to the start job.
    pub cancel: Cancel,
}

/// A started game and its background event stream.
pub struct StartedGame {
    /// The running game.
    pub game: Box<dyn PlaySession>,
    /// Replies of engines and opening book lookups.
    pub events: Box<dyn PlayEventStream>,
}

impl StartedGame {
    /// Bundles a started game with its background replies.
    pub fn new(game: impl PlaySession + 'static, events: impl PlayEventStream + 'static) -> Self {
        Self {
            game: Box::new(game),
            events: Box::new(events),
        }
    }
}

/// What the composer must do after applying an action.
#[derive(Default)]
pub struct PlayEffects {
    /// Run this start job, or none.
    pub start: Option<PlayStart>,
    /// Cancel the running start job.
    pub cancel_start: bool,
    /// Close this old game in a job.
    pub close_game: Option<Box<dyn PlaySession>>,
    /// Save these changed remembered settings.
    pub settings: Option<PlaySettings>,
    /// The finished game tree that leaves this tab when a rematch starts.
    pub hand_over: Option<GameTree>,
}

/// What closing a play tab needs before it can close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayClosing {
    /// The tab can close without asking.
    Ready,
    /// A game is still running and needs the "game is still running" question.
    AskRunning,
    /// The game with moves continues as an ordinary unsaved game tab.
    HandOver(Box<GameTree>),
}

/// Result of finishing a start job.
pub struct PlayFinished {
    /// Whether the result became the tab's game.
    pub accepted: bool,
    /// A stale game that must be closed and dropped.
    pub close: Option<Box<dyn PlaySession>>,
}
