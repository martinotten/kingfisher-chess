//! Spaced-repetition training session over one repertoire.

use std::collections::{BTreeSet, VecDeque};

use kingfisher_domain::schedule_review::{ReviewGrade, Timestamp};
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Move, Position, Role, Square};

use super::error::PracticeError;
use super::read_repertoire::{ExpectedMove, PositionKey, Repertoire};
use super::schedule_progress::{
    DailyLimit, PracticeStats, RepertoireProgress, is_due, is_new,
};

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

/// Level of the currently revealed hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintLevel {
    /// The piece or pieces that can move.
    One,
    /// The origin and destination squares.
    Two,
    /// The full expected move or moves.
    Three,
}

/// A revealed hint for the current card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hint {
    /// The piece types that have a repertoire move.
    Piece {
        /// Possible moving pieces.
        roles: Vec<Role>,
    },
    /// The origin and destination squares of the expected moves.
    Squares {
        /// Possible origin squares.
        from: Vec<Square>,
        /// Possible destination squares.
        to: Vec<Square>,
    },
    /// The expected moves themselves.
    Answer {
        /// Accepted repertoire answers.
        moves: Vec<ExpectedMove>,
    },
}

impl Hint {
    /// Level of this hint.
    pub const fn level(&self) -> HintLevel {
        match self {
            Self::Piece { .. } => HintLevel::One,
            Self::Squares { .. } => HintLevel::Two,
            Self::Answer { .. } => HintLevel::Three,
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

struct SessionRandom(u64);

impl SessionRandom {
    fn below(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^= value >> 31;
        (value % bound as u64) as usize
    }
}

/// One running training session over a repertoire and its progress.
pub struct PracticeSession {
    repertoire: Repertoire,
    progress: RepertoireProgress,
    options: SessionOptions,
    queue: VecDeque<PositionKey>,
    current: Option<PositionKey>,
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
        now: Timestamp,
    ) -> Self {
        let (mut queue, complete) =
            scan_queue(&repertoire, &progress, now, options.daily_new_limit);
        if !complete || progress.cards.len() != repertoire.cards().len() {
            progress.sync(repertoire.cards(), now);
            queue = build_queue(&repertoire, &progress, now, options.daily_new_limit);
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
        let key = self.current.as_ref()?;
        Some(self.view(key))
    }

    /// The repertoire being trained.
    pub fn repertoire(&self) -> &Repertoire {
        &self.repertoire
    }

    /// Current stored progress.
    pub fn progress(&self) -> &RepertoireProgress {
        &self.progress
    }

    /// Answers the current card with `played`.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError::NoCurrentCard`] when no card is waiting and
    /// [`PracticeError::UnknownCard`] for inconsistent progress.
    pub fn answer(
        &mut self,
        played: &Move,
        now: Timestamp,
    ) -> Result<AnswerOutcome, PracticeError> {
        let key = self.current.clone().ok_or(PracticeError::NoCurrentCard)?;
        let position = self
            .repertoire
            .position(&key)
            .cloned()
            .ok_or(PracticeError::NoCurrentCard)?;
        let expected = self.repertoire.expected_moves(&key);
        let correct = expected.iter().any(|item| item.chess_move == *played);
        let played_san = position
            .is_legal(*played)
            .then(|| SanPlus::from_move(position, *played).to_string());
        if !correct {
            self.progress.record_review(&key, ReviewGrade::Again, now)?;
            self.wrong = self.wrong.saturating_add(1);
            self.streak = 0;
            self.queue.push_back(key.clone());
            self.advance_from_queue();
            return Ok(AnswerOutcome {
                correct: false,
                card: key,
                played: *played,
                played_san,
                expected,
                opponent_move: None,
                repeated: true,
                next: self.current(),
            });
        }
        self.progress.record_review(&key, ReviewGrade::Good, now)?;
        self.correct = self.correct.saturating_add(1);
        self.streak = self.streak.saturating_add(1);
        self.best_streak = self.best_streak.max(self.streak);
        let opponent_move = self.after_correct(&key, played);
        Ok(AnswerOutcome {
            correct: true,
            card: key,
            played: *played,
            played_san,
            expected,
            opponent_move,
            repeated: false,
            next: self.current(),
        })
    }

    /// Reveals the next hint level for the current card, if available.
    pub fn next_hint(&mut self) -> Option<Hint> {
        let key = self.current.clone()?;
        if self.hint >= 3 {
            return None;
        }
        self.hint += 1;
        Some(self.build_hint(&key, self.hint))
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

    /// Repertoire statistics at `now`.
    pub fn statistics(&self, now: Timestamp) -> PracticeStats {
        self.progress
            .stats(&self.repertoire, now, self.options.daily_new_limit)
    }

    fn after_correct(&mut self, key: &PositionKey, played: &Move) -> Option<ExpectedMove> {
        if self.options.mode == SessionMode::WholeLines
            && let Some((opponent, next)) = self.follow_line(key, played)
        {
            if let Some(next) = next {
                self.queue.retain(|item| item != &next);
                self.show(&next);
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
        key: &PositionKey,
        played: &Move,
    ) -> Option<(Option<ExpectedMove>, Option<PositionKey>)> {
        let after_user = self
            .repertoire
            .edges_at(key)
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
        let child = reply.child;
        let next = (self.repertoire.card(&child).is_some()
            && !self.visited_line.contains(&child))
        .then(|| child.clone());
        Some((
            Some(ExpectedMove {
                chess_move: reply.chess_move,
                san: reply.san,
            }),
            next,
        ))
    }

    fn advance_from_queue(&mut self) {
        self.hint = 0;
        self.visited_line.clear();
        match self.queue.pop_front() {
            Some(key) => {
                self.visited_line.insert(key.clone());
                self.current = Some(key);
            }
            None => self.current = None,
        }
    }

    fn show(&mut self, key: &PositionKey) {
        self.hint = 0;
        self.visited_line.insert(key.clone());
        self.current = Some(key.clone());
    }

    fn view(&self, key: &PositionKey) -> CardView {
        CardView {
            key: key.clone(),
            position: self
                .repertoire
                .position(key)
                .cloned()
                .unwrap_or_else(Chess::default),
        }
    }

    fn build_hint(&self, key: &PositionKey, level: u8) -> Hint {
        let edges = self.repertoire.edges_at(key);
        match level {
            1 => {
                let mut roles = Vec::new();
                for edge in edges {
                    let role = edge.chess_move.role();
                    if !roles.contains(&role) {
                        roles.push(role);
                    }
                }
                Hint::Piece { roles }
            }
            2 => {
                let mut from = Vec::new();
                let mut to = Vec::new();
                for edge in edges {
                    if let Some(square) = edge.chess_move.from()
                        && !from.contains(&square)
                    {
                        from.push(square);
                    }
                    let square = edge.chess_move.to();
                    if !to.contains(&square) {
                        to.push(square);
                    }
                }
                Hint::Squares { from, to }
            }
            _ => Hint::Answer {
                moves: self.repertoire.expected_moves(key),
            },
        }
    }
}

fn build_queue(
    repertoire: &Repertoire,
    progress: &RepertoireProgress,
    now: Timestamp,
    daily_limit: DailyLimit,
) -> VecDeque<PositionKey> {
    scan_queue(repertoire, progress, now, daily_limit).0
}

fn scan_queue(
    repertoire: &Repertoire,
    progress: &RepertoireProgress,
    now: Timestamp,
    daily_limit: DailyLimit,
) -> (VecDeque<PositionKey>, bool) {
    let used = progress.new_cards_today(now) as usize;
    let allowed = daily_limit.0.saturating_sub(used);
    let mut due = Vec::new();
    let mut new = Vec::with_capacity(allowed.min(repertoire.cards().len()));
    let mut complete = true;
    for (order, card) in repertoire.cards().iter().enumerate() {
        let Some(entry) = progress.cards.get(&card.key) else {
            complete = false;
            continue;
        };
        if is_new(&entry.review) {
            if new.len() < allowed {
                new.push(card.key.clone());
            }
        } else if is_due(&entry.review, now) {
            due.push((entry.review.due, order, card.key.clone()));
        }
    }
    due.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    let mut queue = VecDeque::new();
    queue.extend(due.into_iter().map(|(_, _, key)| key));
    queue.extend(new);
    (queue, complete)
}
