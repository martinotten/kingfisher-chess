//! Spaced-repetition training session over one repertoire.

mod apply_answer;
mod describe_hint;
mod select_cards;

use std::collections::{BTreeSet, VecDeque};

use kingfisher_domain::schedule_review::ReviewGrade;
use shakmaty::{Chess, Move};

use self::describe_hint::build_hint;
use self::select_cards::{SessionRandom, build_queue, scan_queue};
use super::read_repertoire::{ExpectedMove, PositionKey, Repertoire};
use super::schedule_progress::{
    DailyLimit, PracticeStats, PracticeTime, RepertoireProgress, is_due, is_new,
};

pub use self::describe_hint::{Hint, HintLevel};

/// How cards are presented in a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionMode {
    /// Show each due or new card as a single position.
    #[default]
    SinglePositions,
    /// After a correct move, play the opponent's move and follow the line.
    WholeLines,
}

/// Settings for one practice session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionOptions {
    /// Card presentation mode.
    pub mode: SessionMode,
    /// Maximum new cards introduced per day.
    pub daily_new_limit: DailyLimit,
    /// Seed for choosing between several opponent replies.
    pub random_seed: u64,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            mode: SessionMode::SinglePositions,
            daily_new_limit: DailyLimit::default(),
            random_seed: 1,
        }
    }
}

/// The position currently shown to the trainee.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardView {
    /// Identity of the card position.
    pub key: PositionKey,
    /// Board before the answer.
    pub position: Chess,
    /// SAN moves from the repertoire root to this card.
    pub line: Vec<String>,
    /// Squares of the move that reached this position.
    pub last_move: Option<(shakmaty::Square, shakmaty::Square)>,
}

/// What happened when the current card was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerOutcome {
    /// Whether the played move is an accepted repertoire answer.
    pub correct: bool,
    /// The card that was answered.
    pub card: PositionKey,
    /// The move that was played.
    pub played: Move,
    /// SAN of the played move when it was legal in the position.
    pub played_san: Option<String>,
    /// All accepted answers, shown to the trainee after a wrong move.
    pub expected: Vec<ExpectedMove>,
    /// Opponent reply played automatically in whole-line mode.
    pub opponent_move: Option<ExpectedMove>,
    /// Whether a wrong card was scheduled to be repeated later in the session.
    pub repeated: bool,
    /// The card now waiting for an answer, if the session continues.
    pub next: Option<CardView>,
}

/// Counters of the current session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionTotals {
    /// Correct answers in this session.
    pub correct: u32,
    /// Wrong answers in this session.
    pub wrong: u32,
    /// Current streak of correct answers.
    pub streak: u32,
    /// Longest streak of correct answers.
    pub best_streak: u32,
    /// Cards still waiting, including the current one.
    pub remaining: usize,
    /// Current hint level, when a hint was revealed.
    pub hint_level: Option<HintLevel>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Queued {
    key: PositionKey,
    scheduled: bool,
}

/// One running training session over a repertoire and its progress.
pub struct PracticeSession {
    repertoire: Repertoire,
    progress: RepertoireProgress,
    options: SessionOptions,
    queue: VecDeque<Queued>,
    current: Option<Queued>,
    visited_line: BTreeSet<PositionKey>,
    hint: u8,
    correct: u32,
    wrong: u32,
    streak: u32,
    best_streak: u32,
    random: SessionRandom,
}

impl PracticeSession {
    /// Starts a session: due cards first, then new cards up to today's limit.
    pub fn start(
        repertoire: Repertoire,
        mut progress: RepertoireProgress,
        options: SessionOptions,
        time: PracticeTime,
    ) -> Self {
        let (mut queue, complete) =
            scan_queue(&repertoire, &progress, time, options.daily_new_limit);
        if !complete || progress.cards.len() != repertoire.cards().len() {
            progress.sync(repertoire.cards(), time);
            queue = build_queue(&repertoire, &progress, time, options.daily_new_limit);
        }
        let mut session = Self {
            repertoire,
            progress,
            options,
            queue,
            current: None,
            visited_line: BTreeSet::new(),
            hint: 0,
            correct: 0,
            wrong: 0,
            streak: 0,
            best_streak: 0,
            random: SessionRandom(options.random_seed),
        };
        session.advance_from_queue();
        session
    }

    /// The card currently waiting for an answer.
    pub fn current(&self) -> Option<CardView> {
        let queued = self.current.as_ref()?;
        Some(self.view(&queued.key))
    }

    /// The repertoire being trained.
    pub fn repertoire(&self) -> &Repertoire {
        &self.repertoire
    }

    /// Current stored progress.
    pub fn progress(&self) -> &RepertoireProgress {
        &self.progress
    }

    /// Reveals the next hint level for the current card, if available.
    pub fn next_hint(&mut self) -> Option<Hint> {
        let key = self.current.as_ref()?.key.clone();
        if self.hint >= 3 {
            return None;
        }
        self.hint += 1;
        Some(build_hint(&self.repertoire, &key, self.hint))
    }

    /// Current hint level, when a hint was revealed for the current card.
    pub fn hint_level(&self) -> Option<HintLevel> {
        match self.hint {
            1 => Some(HintLevel::One),
            2 => Some(HintLevel::Two),
            3 => Some(HintLevel::Three),
            _ => None,
        }
    }

    /// Skips the current card without changing its progress.
    pub fn skip(&mut self) -> Option<CardView> {
        self.current = None;
        self.advance_from_queue();
        self.current()
    }

    /// Session counters and the current hint level.
    pub fn totals(&self) -> SessionTotals {
        SessionTotals {
            correct: self.correct,
            wrong: self.wrong,
            streak: self.streak,
            best_streak: self.best_streak,
            remaining: self.queue.len() + usize::from(self.current.is_some()),
            hint_level: self.hint_level(),
        }
    }

    /// Repertoire statistics at `time`.
    pub fn statistics(&self, time: PracticeTime) -> PracticeStats {
        self.progress
            .stats(&self.repertoire, time, self.options.daily_new_limit)
    }

    pub(super) fn correct_grade(&self) -> ReviewGrade {
        if self.hint == 0 {
            ReviewGrade::Good
        } else {
            ReviewGrade::Hard
        }
    }

    fn after_correct(
        &mut self,
        current: &Queued,
        played: &Move,
        time: PracticeTime,
    ) -> Option<ExpectedMove> {
        if self.options.mode == SessionMode::WholeLines
            && let Some((opponent, next)) = self.follow_line(current, played, time)
        {
            if let Some(next) = next {
                self.queue.retain(|item| item.key != next.key);
                self.show(next);
            } else {
                self.advance_from_queue();
            }
            return opponent;
        }
        self.advance_from_queue();
        None
    }

    fn follow_line(
        &mut self,
        current: &Queued,
        played: &Move,
        time: PracticeTime,
    ) -> Option<(Option<ExpectedMove>, Option<Queued>)> {
        let after_user = self
            .repertoire
            .edges_at(&current.key)
            .iter()
            .find(|edge| edge.chess_move == *played)?
            .child
            .clone();
        let replies = self.repertoire.edges_at(&after_user);
        if replies.is_empty() {
            return Some((None, None));
        }
        let index = self.random.below(replies.len());
        let reply = replies.get(index)?.clone();
        let next = self.next_queued(&reply.child, time);
        Some((
            Some(ExpectedMove {
                chess_move: reply.chess_move,
                san: reply.san,
            }),
            next,
        ))
    }

    fn next_queued(&self, child: &PositionKey, time: PracticeTime) -> Option<Queued> {
        if self.repertoire.card(child).is_none() || self.visited_line.contains(child) {
            return None;
        }
        let entry = self.progress.cards.get(child)?;
        if is_new(&entry.review) {
            let used = self.progress.new_cards_today(time) as usize;
            return (used < self.options.daily_new_limit.0).then(|| Queued {
                key: child.clone(),
                scheduled: true,
            });
        }
        Some(Queued {
            key: child.clone(),
            scheduled: is_due(&entry.review, time.now),
        })
    }

    fn advance_from_queue(&mut self) {
        self.hint = 0;
        self.visited_line.clear();
        self.current = self.queue.pop_front();
        if let Some(queued) = &self.current {
            self.visited_line.insert(queued.key.clone());
        }
    }

    fn show(&mut self, queued: Queued) {
        self.hint = 0;
        self.visited_line.insert(queued.key.clone());
        self.current = Some(queued);
    }

    fn view(&self, key: &PositionKey) -> CardView {
        let (line, last_move) = self.repertoire.line_to(key);
        CardView {
            key: key.clone(),
            position: self
                .repertoire
                .position(key)
                .cloned()
                .unwrap_or_else(Chess::default),
            line,
            last_move,
        }
    }
}
