//! Evaluates a [`BoardCondition`] over a game's positions.

use std::mem;

use shakmaty::{Board, Chess, Color, Piece, Position, Role};

use kingfisher_domain::game_tree::Step;

use super::describe_condition::{
    BoardCondition, BoardRule, CapturedPiece, MaterialDifference, PieceCounts, PiecePattern,
    PiecesCondition, PlayedMove, StepRelation,
};
use super::error::FilterError;

/// Stateful evaluator for one game.
pub struct ConditionMatcher<'a> {
    condition: &'a BoardCondition,
    state: MatcherState,
    bounds: Bounds,
}

enum MatcherState {
    Single,
    InOrder(usize),
    Consecutive(ConsecutiveState),
}

struct ConsecutiveState {
    previous: Vec<bool>,
    current: Vec<bool>,
}

struct StepContext<'a> {
    position: &'a Chess,
    next: Option<&'a Step>,
    ply: u32,
}

#[derive(Clone, Copy, Default)]
struct Bounds {
    white_pawns: u8,
    black_pawns: u8,
    min_nonking: u8,
}

impl<'a> ConditionMatcher<'a> {
    /// Creates a matcher for one game.
    pub fn new(condition: &'a BoardCondition) -> Self {
        let state = match condition {
            BoardCondition::Steps {
                relation: StepRelation::InOrder,
                ..
            } => MatcherState::InOrder(0),
            BoardCondition::Steps {
                relation: StepRelation::Consecutive,
                steps,
            } => MatcherState::Consecutive(ConsecutiveState {
                previous: vec![false; steps.len()],
                current: vec![false; steps.len()],
            }),
            _ => MatcherState::Single,
        };
        Self {
            condition,
            state,
            bounds: compute_bounds(condition),
        }
    }

    /// Evaluates the condition at one position, returning the first matching ply.
    pub fn advance(&mut self, position: &Chess, next: Option<&Step>, ply: u32) -> Option<u32> {
        let context = StepContext {
            position,
            next,
            ply,
        };
        match self.condition {
            BoardCondition::Exact(target) => (position == target).then_some(ply),
            BoardCondition::Pieces(pieces) => pieces_match(pieces, position.board()).then_some(ply),
            BoardCondition::Steps { relation, steps } => {
                self.advance_steps(*relation, steps, &context)
            }
        }
    }

    /// Whether material has shrunk below every still-reachable requirement.
    pub fn should_prune(&self, position: &Chess) -> bool {
        let counts = current_counts(position.board());
        let total = counts.nonking_total();
        counts.white_pawns() < self.bounds.white_pawns
            || counts.black_pawns() < self.bounds.black_pawns
            || total < self.bounds.min_nonking
    }

    fn advance_steps(
        &mut self,
        relation: StepRelation,
        steps: &[super::describe_condition::Step],
        context: &StepContext<'_>,
    ) -> Option<u32> {
        match &mut self.state {
            MatcherState::Single => (relation == StepRelation::Together
                && steps.iter().all(|step| step_matches(step, context)))
            .then_some(context.ply),
            MatcherState::InOrder(index) => {
                let step = steps.get(*index)?;
                if !step_matches(step, context) {
                    return None;
                }
                *index += 1;
                (*index == steps.len()).then_some(context.ply)
            }
            MatcherState::Consecutive(state) => {
                consecutive_matches(state, steps, context).then_some(context.ply)
            }
        }
    }
}

fn consecutive_matches(
    state: &mut ConsecutiveState,
    steps: &[super::describe_condition::Step],
    context: &StepContext<'_>,
) -> bool {
    for (index, (step, slot)) in steps.iter().zip(state.current.iter_mut()).enumerate() {
        let chain = index == 0 || state.previous.get(index - 1).copied().unwrap_or(false);
        *slot = chain && step_matches(step, context);
    }
    let matched = state.current.last().copied().unwrap_or(false);
    mem::swap(&mut state.previous, &mut state.current);
    matched
}
fn step_matches(step: &super::describe_condition::Step, context: &StepContext<'_>) -> bool {
    step.rules
        .iter()
        .all(|rule| rule_matches(rule, context.position, context.next))
}

fn rule_matches(rule: &BoardRule, position: &Chess, next: Option<&Step>) -> bool {
    match rule {
        BoardRule::Material(material) => {
            counts_match(counts_for(position.board(), Color::White), material.white)
                && counts_match(counts_for(position.board(), Color::Black), material.black)
        }
        BoardRule::MaterialDifference(diff) => difference_matches(diff, position.board()),
        BoardRule::Pieces(pieces) => pieces_match(pieces, position.board()),
        BoardRule::MovePlayed(played) => move_played_matches(*played, next),
        BoardRule::PieceMoved(pattern) => piece_moved_matches(*pattern, position, next),
        BoardRule::PieceCaptured(captured) => piece_captured_matches(*captured, next),
        BoardRule::SideToMove(color) => position.turn() == *color,
    }
}

fn counts_match(actual: PieceCounts, wanted: PieceCounts) -> bool {
    actual == wanted
}

fn difference_matches(diff: &MaterialDifference, board: &Board) -> bool {
    let white = counts_for(board, Color::White);
    let black = counts_for(board, Color::Black);
    i16::from(white.queens) - i16::from(black.queens) == i16::from(diff.queens)
        && i16::from(white.rooks) - i16::from(black.rooks) == i16::from(diff.rooks)
        && i16::from(white.bishops) - i16::from(black.bishops) == i16::from(diff.bishops)
        && i16::from(white.knights) - i16::from(black.knights) == i16::from(diff.knights)
        && i16::from(white.pawns) - i16::from(black.pawns) == i16::from(diff.pawns)
}

fn pieces_match(pieces: &PiecesCondition, board: &Board) -> bool {
    pieces.occupied.iter().all(|wanted| {
        let actual = board.piece_at(wanted.square);
        match wanted.piece {
            Some(piece) => actual == Some(piece),
            None => actual.is_some(),
        }
    }) && pieces
        .empty
        .iter()
        .all(|square| board.piece_at(*square).is_none())
}

fn move_played_matches(played: PlayedMove, next: Option<&Step>) -> bool {
    match (played, next) {
        (PlayedMove::Move(wanted), Some(Step::Move(actual))) => *actual == wanted,
        (PlayedMove::Null, Some(Step::Null)) => true,
        _ => false,
    }
}

fn piece_moved_matches(pattern: PiecePattern, position: &Chess, next: Option<&Step>) -> bool {
    let Some(Step::Move(chess_move)) = next else {
        return false;
    };
    pattern.color.is_none_or(|color| color == position.turn())
        && pattern.role.is_none_or(|role| role == chess_move.role())
}

fn piece_captured_matches(captured: CapturedPiece, next: Option<&Step>) -> bool {
    let Some(Step::Move(chess_move)) = next else {
        return false;
    };
    match captured {
        CapturedPiece::Quiet => chess_move.capture().is_none(),
        CapturedPiece::Any => chess_move.capture().is_some(),
        CapturedPiece::Role(role) => chess_move.capture() == Some(role),
    }
}

#[derive(Clone, Copy)]
struct Counts {
    white: PieceCounts,
    black: PieceCounts,
}

impl Counts {
    fn white_pawns(self) -> u8 {
        self.white.pawns
    }

    fn black_pawns(self) -> u8 {
        self.black.pawns
    }

    fn nonking_total(self) -> u8 {
        self.white
            .queens
            .saturating_add(self.white.rooks)
            .saturating_add(self.white.bishops)
            .saturating_add(self.white.knights)
            .saturating_add(self.white.pawns)
            .saturating_add(self.black.queens)
            .saturating_add(self.black.rooks)
            .saturating_add(self.black.bishops)
            .saturating_add(self.black.knights)
            .saturating_add(self.black.pawns)
    }
}

fn current_counts(board: &Board) -> Counts {
    Counts {
        white: counts_for(board, Color::White),
        black: counts_for(board, Color::Black),
    }
}

fn counts_for(board: &Board, color: Color) -> PieceCounts {
    let own = board.by_color(color);
    PieceCounts {
        queens: (own & board.queens()).count() as u8,
        rooks: (own & board.rooks()).count() as u8,
        bishops: (own & board.bishops()).count() as u8,
        knights: (own & board.knights()).count() as u8,
        pawns: (own & board.pawns()).count() as u8,
    }
}

fn compute_bounds(condition: &BoardCondition) -> Bounds {
    match condition {
        BoardCondition::Exact(target) => {
            let counts = current_counts(target.board());
            Bounds {
                white_pawns: counts.white.pawns,
                black_pawns: counts.black.pawns,
                min_nonking: counts.nonking_total(),
            }
        }
        BoardCondition::Pieces(pieces) => bounds_for_pieces(pieces),
        BoardCondition::Steps { relation, steps } => step_list_bounds(*relation, steps),
    }
}

fn step_list_bounds(relation: StepRelation, steps: &[super::describe_condition::Step]) -> Bounds {
    let rules = || steps.iter().flat_map(|step| step.rules.iter());
    match relation {
        StepRelation::Together => rules().fold(Bounds::default(), |bounds, rule| {
            merge_bounds(bounds, rule_bounds(rule), true)
        }),
        StepRelation::InOrder | StepRelation::Consecutive => {
            fold_minimum_bounds(rules().map(rule_bounds))
        }
    }
}

fn fold_minimum_bounds(bounds: impl Iterator<Item = Bounds>) -> Bounds {
    bounds
        .reduce(|left, right| merge_bounds(left, right, false))
        .unwrap_or_default()
}
fn bounds_for_pieces(pieces: &PiecesCondition) -> Bounds {
    let mut bounds = Bounds::default();
    for wanted in &pieces.occupied {
        bounds.min_nonking = bounds.min_nonking.saturating_add(1);
        if let Some(Piece {
            color,
            role: Role::Pawn,
        }) = wanted.piece
        {
            if color == Color::Black {
                bounds.black_pawns = bounds.black_pawns.saturating_add(1);
            } else {
                bounds.white_pawns = bounds.white_pawns.saturating_add(1);
            }
        }
    }
    bounds.min_nonking = bounds.min_nonking.saturating_sub(2);
    bounds
}

fn rule_bounds(rule: &BoardRule) -> Bounds {
    match rule {
        BoardRule::Material(material) => Bounds {
            white_pawns: material.white.pawns,
            black_pawns: material.black.pawns,
            min_nonking: material
                .white
                .queens
                .saturating_add(material.white.rooks)
                .saturating_add(material.white.bishops)
                .saturating_add(material.white.knights)
                .saturating_add(material.white.pawns)
                .saturating_add(material.black.queens)
                .saturating_add(material.black.rooks)
                .saturating_add(material.black.bishops)
                .saturating_add(material.black.knights)
                .saturating_add(material.black.pawns),
        },
        BoardRule::Pieces(pieces) => bounds_for_pieces(pieces),
        _ => Bounds::default(),
    }
}

fn merge_bounds(left: Bounds, right: Bounds, maximum: bool) -> Bounds {
    let pick = |a: u8, b: u8| if maximum { a.max(b) } else { a.min(b) };
    Bounds {
        white_pawns: pick(left.white_pawns, right.white_pawns),
        black_pawns: pick(left.black_pawns, right.black_pawns),
        min_nonking: pick(left.min_nonking, right.min_nonking),
    }
}

/// Validates a board condition's structure.
///
/// # Errors
///
/// Returns the first [`FilterError`] found.
pub fn validate_condition(condition: &BoardCondition) -> Result<(), FilterError> {
    match condition {
        BoardCondition::Exact(_) => Ok(()),
        BoardCondition::Pieces(pieces) => validate_pieces(pieces),
        BoardCondition::Steps { steps, .. } => validate_steps(steps),
    }
}

fn validate_steps(steps: &[super::describe_condition::Step]) -> Result<(), FilterError> {
    if steps.is_empty() {
        return Err(FilterError::EmptySteps);
    }
    for step in steps {
        if step.rules.is_empty() {
            return Err(FilterError::EmptyStep);
        }
        validate_step_rules(&step.rules)?;
    }
    Ok(())
}

fn validate_step_rules(rules: &[BoardRule]) -> Result<(), FilterError> {
    for (index, rule) in rules.iter().enumerate() {
        if rules
            .iter()
            .take(index)
            .any(|earlier| mem::discriminant(earlier) == mem::discriminant(rule))
        {
            return Err(FilterError::DuplicateRule);
        }
        if let BoardRule::Pieces(pieces) = rule {
            validate_pieces(pieces)?;
        }
    }
    Ok(())
}

fn validate_pieces(pieces: &PiecesCondition) -> Result<(), FilterError> {
    let mut occupied = Vec::new();
    for wanted in &pieces.occupied {
        if occupied.contains(&wanted.square) || pieces.empty.contains(&wanted.square) {
            return Err(FilterError::ConflictingSquares);
        }
        occupied.push(wanted.square);
    }
    let mut empty = Vec::new();
    for square in &pieces.empty {
        if empty.contains(square) {
            return Err(FilterError::ConflictingSquares);
        }
        empty.push(*square);
    }
    Ok(())
}
