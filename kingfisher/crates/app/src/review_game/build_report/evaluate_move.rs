//! Scores and grades one move, including same-search lines and terminal values.

use std::collections::BTreeMap;

use kingfisher_domain::game_tree::{NodeId, Step};
use kingfisher_domain::name_opening::find_opening;
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::{
    GamePhase, MoveContext, MoveQuality, RankedMove, is_sacrifice, judge_move_with, rate_move,
};
use shakmaty::Move;
use shakmaty::{Chess, Color, Position};

use super::super::read_engine_lines::{EvaluatedLine, PositionEvaluation};
use super::super::read_mainline::MainlineData;
use super::MoveReport;

pub(super) fn describe_move(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    index: usize,
) -> MoveReport {
    let side = data.mover(index).unwrap_or(Color::White);
    let node = data
        .nodes
        .get(index + 1)
        .copied()
        .unwrap_or_else(NodeId::root);
    let san = data.sans.get(index).cloned().unwrap_or_default();
    let is_null = matches!(data.steps.get(index), Some(Step::Null));
    let before = position_score(data, analyses, index);
    let after = position_score(data, analyses, index + 1);
    let played_line = played_line(data, analyses, index);
    let current = played_line.map(|line| line.score).or(after);
    let best_move = analyses
        .get(&index)
        .and_then(PositionEvaluation::best_line)
        .and_then(|line| line.sans.first().cloned());
    let rating = if is_null {
        None
    } else {
        before
            .zip(current)
            .and_then(|(previous, now)| rate_move(previous, now, side))
    };
    let (accuracy, centipawn_loss) = match rating {
        Some(rating) => (Some(rating.accuracy), Some(rating.centipawn_loss)),
        None => (None, None),
    };
    let mut report = MoveReport {
        node,
        side,
        san,
        is_null,
        score_before: before,
        score_after: current,
        best_move,
        quality: None,
        accuracy,
        centipawn_loss,
        phase: GamePhase::Opening,
    };
    if !is_null {
        report.quality = judge_position_move(data, analyses, index, &report);
    }
    report
}

fn position_score(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    index: usize,
) -> Option<Score> {
    analyses
        .get(&index)
        .and_then(PositionEvaluation::top_score)
        .or_else(|| terminal_score(data.positions.get(index)?))
}

fn terminal_score(position: &Chess) -> Option<Score> {
    if position.is_checkmate() {
        return Some(Score::Mate(0).resolve_mate_zero(position.turn()));
    }
    position.is_stalemate().then_some(Score::Centipawns(0))
}

fn played_line<'a>(
    data: &MainlineData,
    analyses: &'a BTreeMap<usize, PositionEvaluation>,
    index: usize,
) -> Option<&'a EvaluatedLine> {
    let Step::Move(played) = data.steps.get(index)? else {
        return None;
    };
    analyses.get(&index)?.line_for_move(*played)
}

/// Returns the played move when a bad or accuracy-losing mark needs a
/// same-position search restricted to it.
pub(crate) fn needs_searchmoves(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    index: usize,
) -> Option<Move> {
    let Step::Move(played) = data.steps.get(index)? else {
        return None;
    };
    let before = analyses.get(&index)?;
    if before
        .lines
        .iter()
        .any(|line| line.moves.first() == Some(played))
    {
        return None;
    }
    let report = describe_move(data, analyses, index);
    let bad = matches!(
        report.quality,
        Some(MoveQuality::Dubious | MoveQuality::Mistake | MoveQuality::Blunder)
    );
    let loses = report.centipawn_loss.is_some_and(|loss| loss.value() > 0.0);
    (bad || loses).then_some(*played)
}

fn judge_position_move(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    index: usize,
    report: &MoveReport,
) -> Option<MoveQuality> {
    let before = analyses.get(&index)?;
    let line = played_line(data, analyses, index);
    let current = line.map(|line| line.score).or(report.score_after)?;
    let two_moves_ago = if index == 0 {
        None
    } else {
        analyses
            .get(&(index - 1))
            .and_then(PositionEvaluation::top_score)
    };
    let ranked: Vec<RankedMove<'_>> = before
        .lines
        .iter()
        .map(|line| RankedMove {
            score: line.score,
            san: line.sans.first().map(String::as_str),
        })
        .collect();
    let context = MoveContext {
        two_moves_ago,
        previous: before.top_score(),
        current,
        mover: report.side,
        previous_best: &ranked,
        sacrifice: false,
        played_san: Some(&report.san),
    };
    judge_move_with(&context, || {
        data.positions
            .get(index)
            .zip(data.positions.get(index + 1))
            .is_some_and(|(earlier, later)| is_sacrifice(earlier, later, report.side))
    })
}

pub(crate) fn find_opening_exit(data: &MainlineData) -> Option<super::OpeningExit> {
    let last_named = data
        .positions
        .iter()
        .rposition(|position| find_opening(position).is_some())?;
    if last_named + 1 >= data.positions.len() {
        return None;
    }
    Some(super::OpeningExit {
        ply: last_named,
        move_number: u32::try_from(last_named / 2 + 1).unwrap_or(u32::MAX),
    })
}
