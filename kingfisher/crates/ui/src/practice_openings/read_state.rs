//! Access closures and actions for one opening practice tab.

use std::rc::Rc;
use std::sync::Arc;

use gpui::App;
use kingfisher_app::practice_openings::{
    CardView, Color, CoverageReport, Hint, HintLevel, PracticeError, PracticeNotice, PracticeStats,
    SessionMode, SessionTotals,
};
use shakmaty::Move;

/// What the user should be told after stored progress was loaded.
#[derive(Clone, Debug)]
pub enum PracticeSaveState {
    /// No save has been requested yet.
    Idle,
    /// A background save job is writing the latest progress.
    Saving,
    /// The last save failed and can be retried.
    Failed(Arc<PracticeError>),
    /// The latest progress was written.
    Saved,
}

/// The last answer shown in the training area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PracticeFeedback {
    /// A correct answer; only present after the move was accepted.
    Correct {
        /// SAN of the accepted move.
        played: Option<String>,
        /// SAN of the automatically played opponent reply, in whole-line mode.
        opponent: Option<String>,
    },
    /// A wrong answer, without revealing the expected move.
    Wrong {
        /// SAN of the attempted move when it was legal.
        played: Option<String>,
    },
    /// The answer was shown before the move was accepted.
    AnswerShown {
        /// Accepted moves shown to the trainee.
        moves: Vec<String>,
    },
}

/// Data shown during a running practice session.
#[derive(Clone, Debug)]
pub struct PracticeTraining {
    /// Card currently on the board.
    pub card: Option<CardView>,
    /// Session counters.
    pub totals: SessionTotals,
    /// Currently displayed hint, if any.
    pub hint: Option<Hint>,
    /// Hint level, independent from the level stored in the hint value.
    pub hint_level: Option<HintLevel>,
    /// Feedback from the previous answer, until the user continues.
    pub feedback: Option<PracticeFeedback>,
}

/// Summary shown after the session queue is empty.
#[derive(Clone, Debug)]
pub struct PracticeResult {
    /// Final session counters.
    pub totals: SessionTotals,
    /// Updated repertoire statistics after the session.
    pub stats: PracticeStats,
}

/// The active screen of the practice tab.
#[derive(Clone, Debug)]
pub enum PracticeScreen {
    /// Overview before a session.
    Overview,
    /// Board and card training.
    Training(PracticeTraining),
    /// Final session summary.
    Result(PracticeResult),
}

/// What the practice view shows for one repertoire tab.
#[derive(Clone, Debug)]
pub struct PracticeViewState {
    /// Display name of the open repertoire, usually its file name.
    pub repertoire_name: String,
    /// Trained colour.
    pub color: Color,
    /// Card presentation mode.
    pub mode: SessionMode,
    /// Current repertoire statistics.
    pub stats: PracticeStats,
    /// Opponent replies without a repertoire answer.
    pub gaps: CoverageReport,
    /// Notice about an unreadable or newer progress file.
    pub notice: Option<PracticeNotice>,
    /// Current progress file status.
    pub save: PracticeSaveState,
    /// Active screen.
    pub screen: PracticeScreen,
}

/// What the practice view asks its owner to change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PracticeAction {
    /// Choose the trained colour.
    SetColor(Color),
    /// Choose single positions or whole lines.
    SetMode(SessionMode),
    /// Start a new training session from the overview or result.
    StartSession,
    /// Reveal the next hint level.
    RevealHint,
    /// Reveal the complete answer.
    ShowAnswer,
    /// Answer the current card with a move from the board.
    Answer(Move),
    /// Continue after feedback.
    Next,
    /// Return to the overview.
    BackToOverview,
    /// Retry a failed progress write.
    RetrySave,
}

type PracticeReader = Rc<dyn Fn(&App) -> Option<PracticeViewState>>;
type PracticeUpdater =
    Rc<dyn Fn(&mut App, &PracticeAction) -> Result<Option<PracticeViewState>, PracticeError>>;

/// The read and update closures that connect a view to its owner.
pub struct PracticeAccess {
    read: PracticeReader,
    update: PracticeUpdater,
}

impl PracticeAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<PracticeViewState> + 'static,
        update: impl Fn(&mut App, &PracticeAction) -> Result<Option<PracticeViewState>, PracticeError>
        + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current state, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<PracticeViewState> {
        (self.read)(cx)
    }

    /// Applies an action and returns the new state.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: &PracticeAction,
    ) -> Result<Option<PracticeViewState>, PracticeError> {
        (self.update)(cx, action)
    }
}
