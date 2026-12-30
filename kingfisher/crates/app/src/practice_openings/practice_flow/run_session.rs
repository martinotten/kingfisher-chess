//! Answering, continuing and leaving a practice session.

use std::sync::Arc;

use shakmaty::Move;

use super::super::error::PracticeError;
use super::super::schedule_progress::PracticeTime;
use super::{
    PracticeFeedback, PracticeFlow, PracticeResult, PracticeSaveState, PracticeScreen,
    PracticeTraining,
};

impl PracticeFlow {
    pub(super) fn answer(&mut self, played: Move, now: PracticeTime) -> Result<(), PracticeError> {
        let Some(session) = self.session.as_mut() else {
            return Err(PracticeError::NoCurrentCard);
        };
        let card = session.current().ok_or(PracticeError::NoCurrentCard)?;
        let outcome = session.answer(&played, now)?;
        let totals = session.totals();
        self.opened.progress = session.progress().clone();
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

    pub(super) fn next(&mut self, now: PracticeTime) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let feedback = match &self.view.screen {
            PracticeScreen::Training(training) => training.feedback.clone(),
            PracticeScreen::Overview | PracticeScreen::Loading(_) | PracticeScreen::Result(_) => {
                return;
            }
        };
        if feedback.is_none() {
            return;
        }
        let card = session.current();
        let totals = session.totals();
        self.ensure_stats(now);
        self.view.screen = match card {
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

    pub(super) fn back_to_overview(&mut self, now: PracticeTime) {
        self.session = None;
        self.ensure_stats(now);
        self.view.screen = PracticeScreen::Overview;
    }

    pub(super) fn mark_progress_changed(&mut self) {
        self.progress_version = self.progress_version.saturating_add(1);
        self.unsaved = true;
        self.stats_dirty = true;
        self.view.save = PracticeSaveState::Saving;
    }
}
