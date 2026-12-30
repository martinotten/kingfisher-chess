//! Answering a card, updating progress and following whole lines.

use shakmaty::san::SanPlus;
use shakmaty::{Move, Position};

use kingfisher_domain::schedule_review::ReviewGrade;

use super::super::error::PracticeError;
use super::super::read_repertoire::ExpectedMove;
use super::super::schedule_progress::PracticeTime;
use super::{AnswerOutcome, PracticeSession, Queued};

struct AnswerAttempt {
    played: Move,
    played_san: Option<String>,
    expected: Vec<ExpectedMove>,
    correct: bool,
}

impl PracticeSession {
    /// Answers the current card with `played`.
    ///
    /// Grade table: no hint shows the scheduler `Good`; one or two hints show
    /// `Hard`; after hint three showed the full answer a correct move counts as
    /// a wrong answer, is graded `Again` and is repeated later in the session.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError::NoCurrentCard`] when no card is waiting and
    /// [`PracticeError::UnknownCard`] for inconsistent progress.
    pub fn answer(
        &mut self,
        played: &Move,
        time: PracticeTime,
    ) -> Result<AnswerOutcome, PracticeError> {
        let queued = self.current.clone().ok_or(PracticeError::NoCurrentCard)?;
        let attempt = self.prepare_attempt(&queued, played)?;
        if attempt.correct && self.hint < 3 {
            self.apply_correct(queued, attempt, time)
        } else {
            self.apply_wrong(queued, attempt, time)
        }
    }

    fn prepare_attempt(
        &self,
        queued: &Queued,
        played: &Move,
    ) -> Result<AnswerAttempt, PracticeError> {
        let position = self
            .repertoire
            .position(&queued.key)
            .cloned()
            .ok_or(PracticeError::NoCurrentCard)?;
        let expected = self.repertoire.expected_moves(&queued.key);
        let correct = expected.iter().any(|item| item.chess_move == *played);
        let played_san = position
            .is_legal(*played)
            .then(|| SanPlus::from_move(position, *played).to_string());
        Ok(AnswerAttempt {
            played: *played,
            played_san,
            expected,
            correct,
        })
    }

    fn apply_wrong(
        &mut self,
        queued: Queued,
        attempt: AnswerAttempt,
        time: PracticeTime,
    ) -> Result<AnswerOutcome, PracticeError> {
        if queued.scheduled {
            self.progress
                .record_review(&queued.key, ReviewGrade::Again, time)?;
        }
        self.wrong = self.wrong.saturating_add(1);
        self.streak = 0;
        let key = queued.key.clone();
        self.queue.push_back(queued);
        self.advance_from_queue();
        Ok(AnswerOutcome {
            correct: false,
            card: key,
            played: attempt.played,
            played_san: attempt.played_san,
            expected: attempt.expected,
            opponent_move: None,
            repeated: true,
            next: self.current(),
        })
    }

    fn apply_correct(
        &mut self,
        queued: Queued,
        attempt: AnswerAttempt,
        time: PracticeTime,
    ) -> Result<AnswerOutcome, PracticeError> {
        if queued.scheduled {
            self.progress
                .record_review(&queued.key, self.correct_grade(), time)?;
        }
        self.correct = self.correct.saturating_add(1);
        self.streak = self.streak.saturating_add(1);
        self.best_streak = self.best_streak.max(self.streak);
        let opponent_move = self.after_correct(&queued, &attempt.played, time);
        Ok(AnswerOutcome {
            correct: true,
            card: queued.key,
            played: attempt.played,
            played_san: attempt.played_san,
            expected: attempt.expected,
            opponent_move,
            repeated: false,
            next: self.current(),
        })
    }
}
