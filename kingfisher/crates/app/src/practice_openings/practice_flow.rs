//! One opening practice flow: session, screen, feedback, hints and saving.

use std::sync::Arc;

use shakmaty::Move;

use super::error::PracticeError;
use super::find_gaps::CoverageReport;
use super::open_repertoire::OpenedRepertoire;
use super::play_session::{
    CardView, Hint, HintLevel, PracticeSession, SessionMode, SessionOptions, SessionTotals,
};
use super::port::PracticeNotice;
use super::schedule_progress::{PracticeStats, PracticeTime, RepertoireProgress};

mod open_progress;
mod run_session;
mod save_progress;

use self::open_progress::{InFlightOpen, OpenTarget};
pub use self::open_progress::{PracticeOpenRequest, PracticeOpenResult};
use self::save_progress::InFlightSave;
pub use self::save_progress::{PracticeSaveRequest, PracticeSaveResult};

/// What the practice view shows for one repertoire tab.
#[derive(Clone, Debug)]
pub struct PracticeViewState {
    /// Display name of the open repertoire, usually its file name.
    pub repertoire_name: String,
    /// Trained colour.
    pub color: shakmaty::Color,
    /// Card presentation mode.
    pub mode: SessionMode,
    /// Current repertoire statistics.
    pub stats: Arc<PracticeStats>,
    /// Opponent replies without a repertoire answer.
    pub gaps: Arc<CoverageReport>,
    /// Notice about an unreadable or newer progress file.
    pub notice: Option<PracticeNotice>,
    /// Current progress file status.
    pub save: PracticeSaveState,
    /// Error of the last failed colour open.
    pub open_error: Option<Arc<PracticeError>>,
    /// Active screen.
    pub screen: PracticeScreen,
}

/// The active screen of the practice tab.
#[derive(Clone, Debug)]
pub enum PracticeScreen {
    /// Overview before a session.
    Overview,
    /// A repertoire is being opened for another colour.
    Loading(shakmaty::Color),
    /// Board and card training.
    Training(Box<PracticeTraining>),
    /// Final session summary.
    Result(PracticeResult),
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
    /// A wrong answer, without revealing the expected move until asked.
    Wrong {
        /// SAN of the attempted move when it was legal.
        played: Option<String>,
        /// Accepted moves revealed after the wrong answer, when asked for.
        answer: Option<Vec<String>>,
    },
    /// The answer was shown before the move was accepted.
    AnswerShown {
        /// Accepted moves shown to the trainee.
        moves: Vec<String>,
    },
}

/// Summary shown after the session queue is empty.
#[derive(Clone, Debug)]
pub struct PracticeResult {
    /// Final session counters.
    pub totals: SessionTotals,
    /// Updated repertoire statistics after the session.
    pub stats: Arc<PracticeStats>,
}

/// Current progress file status.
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

/// What the practice view asks its owner to change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PracticeAction {
    /// Choose the trained colour.
    SetColor(shakmaty::Color),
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

/// State machine of one opening practice tab.
pub struct PracticeFlow {
    opened: OpenedRepertoire,
    view: PracticeViewState,
    session: Option<PracticeSession>,
    progress_version: u64,
    next_order: u64,
    in_flight: Option<InFlightSave>,
    unsaved: bool,
    stats_dirty: bool,
    stats_day: i64,
    next_open_order: u64,
    desired_open: Option<OpenTarget>,
    open_in_flight: Option<InFlightOpen>,
    previous_view: Option<PracticeViewState>,
}

impl PracticeFlow {
    /// Creates the overview flow for an opened repertoire at `now`.
    pub fn new(
        opened: OpenedRepertoire,
        repertoire_name: impl Into<String>,
        now: PracticeTime,
    ) -> Self {
        let options = SessionOptions::default();
        let stats = Arc::new(opened.progress.stats(
            &opened.repertoire,
            now,
            options.daily_new_limit,
        ));
        let gaps = Arc::new(opened.repertoire.coverage(None));
        let color = opened.repertoire.color();
        let notice = opened.notice.clone();
        Self {
            opened,
            view: PracticeViewState {
                repertoire_name: repertoire_name.into(),
                color,
                mode: options.mode,
                stats,
                gaps,
                notice,
                save: PracticeSaveState::Idle,
                open_error: None,
                screen: PracticeScreen::Overview,
            },
            session: None,
            progress_version: 0,
            next_order: 1,
            in_flight: None,
            unsaved: false,
            stats_dirty: false,
            stats_day: now.day(),
            next_open_order: 1,
            desired_open: None,
            open_in_flight: None,
            previous_view: None,
        }
    }

    /// The current display state at `now`.
    pub fn snapshot(&mut self, now: PracticeTime) -> PracticeViewState {
        self.ensure_stats(now);
        self.view.clone()
    }

    /// The latest stored progress, including answers of the current session.
    pub const fn progress(&self) -> &RepertoireProgress {
        &self.opened.progress
    }

    /// Whether progress has changed since the last successful write.
    pub const fn has_unsaved(&self) -> bool {
        self.unsaved
    }

    /// Applies one action from the view at `now`.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError::NoCurrentCard`] or [`PracticeError::UnknownCard`]
    /// when an answer cannot be recorded.
    pub fn apply(
        &mut self,
        action: PracticeAction,
        now: PracticeTime,
    ) -> Result<(), PracticeError> {
        if matches!(self.view.screen, PracticeScreen::Loading(_)) {
            if let PracticeAction::SetColor(color) = action {
                self.change_color(color);
            }
            return Ok(());
        }
        match action {
            PracticeAction::SetColor(color) => self.change_color(color),
            PracticeAction::SetMode(mode) => self.view.mode = mode,
            PracticeAction::StartSession => self.start_session(now),
            PracticeAction::RevealHint => self.reveal_hint(),
            PracticeAction::ShowAnswer => self.show_answer(now)?,
            PracticeAction::Answer(played) => self.answer(played, now)?,
            PracticeAction::Next => self.next(now),
            PracticeAction::BackToOverview => self.back_to_overview(now),
            PracticeAction::RetrySave => self.retry_save(),
        }
        Ok(())
    }

    fn ensure_stats(&mut self, now: PracticeTime) {
        if !self.stats_dirty && self.stats_day == now.day() {
            return;
        }
        let stats = Arc::new(self.opened.progress.stats(
            &self.opened.repertoire,
            now,
            SessionOptions::default().daily_new_limit,
        ));
        self.view.stats = Arc::clone(&stats);
        if let PracticeScreen::Result(result) = &mut self.view.screen {
            result.stats = stats;
        }
        self.stats_dirty = false;
        self.stats_day = now.day();
    }

    fn start_session(&mut self, now: PracticeTime) {
        self.ensure_stats(now);
        let options = SessionOptions {
            mode: self.view.mode,
            ..SessionOptions::default()
        };
        let session = self.opened.start_session(options, now);
        let totals = session.totals();
        self.opened.progress = session.progress().clone();
        self.session = Some(session);
        self.view.screen = match self.session.as_ref().and_then(PracticeSession::current) {
            Some(card) => PracticeScreen::Training(Box::new(PracticeTraining {
                card: Some(card),
                totals,
                hint: None,
                hint_level: None,
                feedback: None,
            })),
            None => PracticeScreen::Result(PracticeResult {
                totals,
                stats: Arc::clone(&self.view.stats),
            }),
        };
    }

    fn reveal_hint(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let PracticeScreen::Training(training) = &mut self.view.screen else {
            return;
        };
        if training.card.is_none() || training.feedback.is_some() {
            return;
        }
        let hint = session.next_hint();
        let hint_level = session.hint_level();
        training.hint = hint;
        training.hint_level = hint_level;
        training.totals = session.totals();
    }

    fn show_answer(&mut self, now: PracticeTime) -> Result<(), PracticeError> {
        let Some(session) = self.session.as_ref() else {
            return Ok(());
        };
        let (card_key, show_before_answer, show_after_wrong) = match &self.view.screen {
            PracticeScreen::Training(training) => {
                let Some(card) = training.card.as_ref() else {
                    return Ok(());
                };
                (
                    card.key.clone(),
                    training.feedback.is_none() && training.hint_level != Some(HintLevel::Three),
                    matches!(
                        training.feedback,
                        Some(PracticeFeedback::Wrong { answer: None, .. })
                    ),
                )
            }
            PracticeScreen::Overview | PracticeScreen::Loading(_) | PracticeScreen::Result(_) => {
                return Ok(());
            }
        };
        if !show_before_answer && !show_after_wrong {
            return Ok(());
        }
        let moves: Vec<String> = session
            .repertoire()
            .expected_moves(&card_key)
            .into_iter()
            .map(|item| item.san)
            .collect();
        if show_before_answer {
            let Some(session) = self.session.as_mut() else {
                return Ok(());
            };
            session.reveal_answer(now)?;
            self.opened.progress = session.progress().clone();
            let totals = session.totals();
            if let PracticeScreen::Training(training) = &mut self.view.screen {
                training.totals = totals;
                training.hint = None;
                training.hint_level = None;
                training.feedback = Some(PracticeFeedback::AnswerShown { moves });
            }
            self.mark_progress_changed();
        } else if let PracticeScreen::Training(training) = &mut self.view.screen
            && let Some(PracticeFeedback::Wrong { answer, .. }) = &mut training.feedback
        {
            *answer = Some(moves);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
