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

mod save_progress;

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

/// The active screen of the practice tab.
#[derive(Clone, Debug)]
pub enum PracticeScreen {
    /// Overview before a session.
    Overview,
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
    pub stats: PracticeStats,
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
    time: PracticeTime,
    progress_version: u64,
    next_order: u64,
    in_flight: Option<InFlightSave>,
    pending_save: bool,
}

impl PracticeFlow {
    /// Creates the overview flow for an opened repertoire.
    pub fn new(
        opened: OpenedRepertoire,
        repertoire_name: impl Into<String>,
        time: PracticeTime,
    ) -> Self {
        let options = SessionOptions::default();
        let stats = opened
            .progress
            .stats(&opened.repertoire, time, options.daily_new_limit);
        let gaps = opened.repertoire.coverage(None);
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
                screen: PracticeScreen::Overview,
            },
            session: None,
            time,
            progress_version: 0,
            next_order: 1,
            in_flight: None,
            pending_save: false,
        }
    }

    /// The current display state.
    pub fn snapshot(&self) -> PracticeViewState {
        self.view.clone()
    }

    /// The latest stored progress, including answers of the current session.
    pub const fn progress(&self) -> &RepertoireProgress {
        &self.opened.progress
    }

    /// Applies one action from the view.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError::NoCurrentCard`] or [`PracticeError::UnknownCard`]
    /// when an answer cannot be recorded.
    pub fn apply(&mut self, action: PracticeAction) -> Result<(), PracticeError> {
        match action {
            PracticeAction::SetColor(color) => self.view.color = color,
            PracticeAction::SetMode(mode) => self.view.mode = mode,
            PracticeAction::StartSession => self.start_session(),
            PracticeAction::RevealHint => self.reveal_hint(),
            PracticeAction::ShowAnswer => self.show_answer(),
            PracticeAction::Answer(played) => self.answer(played)?,
            PracticeAction::Next => self.next(),
            PracticeAction::BackToOverview => self.back_to_overview(),
            PracticeAction::RetrySave => self.retry_save(),
        }
        Ok(())
    }

    fn start_session(&mut self) {
        let options = SessionOptions {
            mode: self.view.mode,
            ..SessionOptions::default()
        };
        let session = self.opened.start_session(options, self.time);
        let totals = session.totals();
        let stats = session.statistics(self.time);
        self.opened.progress = session.progress().clone();
        self.view.stats = stats.clone();
        self.session = Some(session);
        self.view.screen = match self.session.as_ref().and_then(PracticeSession::current) {
            Some(card) => PracticeScreen::Training(Box::new(PracticeTraining {
                card: Some(card),
                totals,
                hint: None,
                hint_level: None,
                feedback: None,
            })),
            None => PracticeScreen::Result(PracticeResult { totals, stats }),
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

    fn show_answer(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let PracticeScreen::Training(training) = &mut self.view.screen else {
            return;
        };
        let Some(card) = training.card.as_ref() else {
            return;
        };
        let show_before_answer =
            training.feedback.is_none() && training.hint_level != Some(HintLevel::Three);
        let show_after_wrong = matches!(
            training.feedback,
            Some(PracticeFeedback::Wrong { answer: None, .. })
        );
        if !show_before_answer && !show_after_wrong {
            return;
        }
        let moves: Vec<String> = session
            .repertoire()
            .expected_moves(&card.key)
            .into_iter()
            .map(|item| item.san)
            .collect();
        if show_before_answer {
            training.hint = None;
            training.hint_level = None;
            training.feedback = Some(PracticeFeedback::AnswerShown { moves });
        } else if let Some(PracticeFeedback::Wrong { answer, .. }) = &mut training.feedback {
            *answer = Some(moves);
        }
    }

    fn answer(&mut self, played: Move) -> Result<(), PracticeError> {
        let Some(session) = self.session.as_mut() else {
            return Err(PracticeError::NoCurrentCard);
        };
        let card = session.current().ok_or(PracticeError::NoCurrentCard)?;
        let outcome = session.answer(&played, self.time)?;
        let totals = session.totals();
        let stats = session.statistics(self.time);
        self.opened.progress = session.progress().clone();
        self.view.stats = stats;
        let feedback = if outcome.correct {
            PracticeFeedback::Correct {
                played: outcome.played_san,
                opponent: outcome.opponent_move.as_ref().map(|item| item.san.clone()),
            }
        } else {
            PracticeFeedback::Wrong {
                played: outcome.played_san,
                answer: None,
            }
        };
        if let PracticeScreen::Training(training) = &mut self.view.screen {
            training.card = Some(card);
            training.totals = totals;
            training.hint = None;
            training.hint_level = None;
            training.feedback = Some(feedback);
        }
        self.mark_progress_changed();
        Ok(())
    }

    fn next(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let feedback = match &self.view.screen {
            PracticeScreen::Training(training) => training.feedback.clone(),
            PracticeScreen::Overview | PracticeScreen::Result(_) => return,
        };
        let Some(feedback) = feedback else {
            return;
        };
        if matches!(feedback, PracticeFeedback::AnswerShown { .. }) {
            session.skip();
        }
        let card = session.current();
        let totals = session.totals();
        let stats = session.statistics(self.time);
        self.opened.progress = session.progress().clone();
        self.view.stats = stats.clone();
        self.view.screen = match card {
            Some(card) => PracticeScreen::Training(Box::new(PracticeTraining {
                card: Some(card),
                totals,
                hint: None,
                hint_level: None,
                feedback: None,
            })),
            None => PracticeScreen::Result(PracticeResult { totals, stats }),
        };
    }

    fn back_to_overview(&mut self) {
        self.session = None;
        self.view.screen = PracticeScreen::Overview;
        self.view.stats = self.opened.progress.stats(
            &self.opened.repertoire,
            self.time,
            SessionOptions::default().daily_new_limit,
        );
    }

    fn mark_progress_changed(&mut self) {
        self.progress_version = self.progress_version.saturating_add(1);
        self.pending_save = true;
        self.view.save = PracticeSaveState::Saving;
    }
}

#[cfg(test)]
mod tests;
