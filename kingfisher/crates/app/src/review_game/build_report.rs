//! Builds the typed game report and partial progress from position analyses.

use std::collections::BTreeMap;

use kingfisher_domain::count_material::count_material;
use kingfisher_domain::edit_tree::{Applied, Edit, Editor, Revision};
use kingfisher_domain::game_tree::{Glyph, NodeId, Step};
use kingfisher_domain::name_opening::find_opening;
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::{
    Accuracy, Centipawns, ChartMode, ChartSeries, GamePhase, GameRating, INITIAL_EVAL, MoveContext,
    MoveQuality, RankedMove, RatedMove, build_chart_series, judge_move, rate_game, rate_move,
};
use shakmaty::{Chess, Color, Position};

use super::describe_review::ReviewRequest;
use super::error::ReviewError;
use super::read_engine_lines::PositionEvaluation;
use super::read_mainline::MainlineData;

/// One main-line move with scores, best move and quality.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveReport {
    /// Node of the move in the tree.
    pub node: NodeId,
    /// Side that played the move.
    pub side: Color,
    /// SAN of the move, or `null` for a null move.
    pub san: String,
    /// Whether the move is a null move.
    pub is_null: bool,
    /// Evaluation before the move, White's view.
    pub score_before: Option<Score>,
    /// Evaluation after the move, White's view.
    pub score_after: Option<Score>,
    /// Best move SAN from the position before the move.
    pub best_move: Option<String>,
    /// Move quality from the domain rules.
    pub quality: Option<MoveQuality>,
    /// Accuracy of the move.
    pub accuracy: Option<Accuracy>,
    /// Centipawns lost by the move.
    pub centipawn_loss: Option<Centipawns>,
    /// Game phase of the move.
    pub phase: GamePhase,
}

/// Quality counts, accuracy and loss of the moves in one phase.
#[derive(Clone, Debug, PartialEq)]
pub struct PhaseReport {
    /// The phase.
    pub phase: GamePhase,
    /// Number of main-line plies in this phase.
    pub plies: usize,
    /// Rating of the moves in this phase.
    pub rating: GameRating,
}

/// Where the game left the known opening positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningExit {
    /// Zero-based index of the first move after the opening book.
    pub ply: usize,
    /// One-based full-move number of that move.
    pub move_number: u32,
}

/// Partial review state while the engine is still running or stopped early.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartialReview {
    /// Rating of the moves analysed so far.
    pub rating: GameRating,
    /// Move reports from the analysed positions.
    pub moves: Vec<MoveReport>,
}

/// Report for a whole game with the edits that write it into the tree.
#[derive(Clone, Debug)]
pub struct GameReport {
    /// Revision of the tree snapshot the report was made for.
    pub revision: Revision,
    /// Overall accuracy, average loss and quality counts per side.
    pub rating: GameRating,
    /// Per-phase ratings and quality counts.
    pub phases: Vec<PhaseReport>,
    /// Evaluation chart series over the main line.
    pub chart: ChartSeries,
    /// Where the game left the opening book, when compared with it.
    pub opening_left: Option<OpeningExit>,
    /// Per-move report.
    pub moves: Vec<MoveReport>,
    edits: Vec<Edit>,
}

impl GameReport {
    /// The edits that write the report into the game.
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    /// Applies all edits as one undo step when the editor still has the
    /// revision this report was made for.
    ///
    /// # Errors
    ///
    /// Returns [`ReviewError::GameChanged`] when the revision differs, and
    /// [`ReviewError::Edit`] when the domain refuses an edit.
    pub fn apply(&self, editor: &mut Editor) -> Result<Applied, ReviewError> {
        if editor.revision() != self.revision {
            return Err(ReviewError::GameChanged);
        }
        Ok(editor.apply_all(self.edits.clone())?)
    }
}

struct ScoredGame {
    rating: GameRating,
    phases: Vec<PhaseReport>,
    chart: ChartSeries,
    moves: Vec<MoveReport>,
}

/// Builds the complete report for a finished set of analyses.
pub(super) fn build_report(
    request: &ReviewRequest,
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
) -> GameReport {
    let scored = score_game(data, analyses);
    let opening_left = request
        .options
        .compare_with_book
        .then(|| find_opening_exit(data))
        .flatten();
    let input = super::build_edits::EditInput {
        request,
        data,
        analyses,
        moves: &scored.moves,
        opening_left,
    };
    let edits = super::build_edits::build_edits(&input);
    GameReport {
        revision: request.revision,
        rating: scored.rating,
        phases: scored.phases,
        chart: scored.chart,
        opening_left,
        moves: scored.moves,
        edits,
    }
}

/// Builds the partial rating and move reports from analysed positions.
pub(super) fn build_partial(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
) -> PartialReview {
    let (moves, glyphs) = prepare_moves(data, analyses);
    let starting = starting_score(analyses);
    let rated = build_rated(data, analyses, &moves, &glyphs);
    PartialReview {
        rating: rate_game(&rated, starting),
        moves,
    }
}

fn starting_score(analyses: &BTreeMap<usize, PositionEvaluation>) -> Score {
    analyses
        .get(&0)
        .and_then(PositionEvaluation::top_score)
        .unwrap_or(INITIAL_EVAL)
}

fn prepare_moves(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
) -> (Vec<MoveReport>, Vec<Vec<Glyph>>) {
    let count = data.move_count();
    let mut moves = Vec::with_capacity(count);
    let mut glyphs: Vec<Vec<Glyph>> = Vec::with_capacity(count);
    for index in 0..count {
        let (report, quality) = describe_move(data, analyses, index);
        glyphs.push(quality.map(|item| vec![item.glyph()]).unwrap_or_default());
        moves.push(report);
    }
    (moves, glyphs)
}

fn build_rated<'a>(
    data: &'a MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    moves: &[MoveReport],
    glyphs: &'a [Vec<Glyph>],
) -> Vec<RatedMove<'a>> {
    moves
        .iter()
        .zip(glyphs.iter())
        .enumerate()
        .map(|(index, (report, glyph))| RatedMove {
            side: report.side,
            score: report.score_after,
            wdl: analyses
                .get(&(index + 1))
                .and_then(PositionEvaluation::top_wdl),
            glyphs: glyph.as_slice(),
            position: data.positions.get(index + 1),
        })
        .collect()
}

fn score_game(data: &MainlineData, analyses: &BTreeMap<usize, PositionEvaluation>) -> ScoredGame {
    let (mut moves, glyphs) = prepare_moves(data, analyses);
    let starting = starting_score(analyses);
    let rated = build_rated(data, analyses, &moves, &glyphs);
    let rating = rate_game(&rated, starting);
    let chart = build_chart_series(&rated, ChartMode::Cp);
    let phases = build_phases(&chart, &rated, analyses);
    for (index, report) in moves.iter_mut().enumerate() {
        report.phase = chart.phases.phase_at(index);
    }
    ScoredGame {
        rating,
        phases,
        chart,
        moves,
    }
}

fn describe_move(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    index: usize,
) -> (MoveReport, Option<MoveQuality>) {
    let side = data.mover(index).unwrap_or(Color::White);
    let node = data
        .nodes
        .get(index + 1)
        .copied()
        .unwrap_or_else(NodeId::root);
    let san = data.sans.get(index).cloned().unwrap_or_default();
    let before = analyses.get(&index).and_then(PositionEvaluation::top_score);
    let after = analyses
        .get(&(index + 1))
        .and_then(PositionEvaluation::top_score);
    let best_move = analyses
        .get(&index)
        .and_then(PositionEvaluation::best_line)
        .and_then(|line| line.sans.first().cloned());
    let is_null = matches!(data.steps.get(index), Some(Step::Null));
    let rating = match (before, after) {
        (Some(previous), Some(current)) => rate_move(previous, current, side),
        _ => None,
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
        score_after: after,
        best_move,
        quality: None,
        accuracy,
        centipawn_loss,
        phase: GamePhase::Opening,
    };
    if !is_null {
        report.quality = judge_position_move(data, analyses, index, &report);
    }
    let quality = report.quality;
    (report, quality)
}

fn judge_position_move(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    index: usize,
    report: &MoveReport,
) -> Option<MoveQuality> {
    let before = analyses.get(&index)?;
    let after = analyses.get(&(index + 1))?.top_score()?;
    let previous = before.top_score();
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
    let sacrifice = is_sacrifice(data.positions.get(index + 1)?, report.side);
    let context = MoveContext {
        two_moves_ago,
        previous,
        current: after,
        mover: report.side,
        previous_best: &ranked,
        sacrifice,
        played_san: Some(&report.san),
    };
    judge_move(&context)
}

fn is_sacrifice(after_move: &Chess, side: Color) -> bool {
    let before = mover_material(after_move, side);
    let mut lowest = before;
    for mv in after_move.legal_moves() {
        if !mv.is_capture() {
            continue;
        }
        let next = after_move.clone().play(mv).unwrap_or(after_move.clone());
        lowest = lowest.min(mover_material(&next, side));
    }
    before - lowest >= 2
}

fn mover_material(position: &Chess, side: Color) -> i32 {
    let advantage = count_material(position).advantage.0;
    if side == Color::White {
        advantage
    } else {
        -advantage
    }
}

fn build_phases(
    chart: &ChartSeries,
    rated: &[RatedMove<'_>],
    analyses: &BTreeMap<usize, PositionEvaluation>,
) -> Vec<PhaseReport> {
    let mut phases = Vec::new();
    for phase in [
        GamePhase::Opening,
        GamePhase::Middlegame,
        GamePhase::Endgame,
    ] {
        let Some((start, end)) = phase_range(chart, rated.len(), phase) else {
            continue;
        };
        let starting = analyses
            .get(&start)
            .and_then(PositionEvaluation::top_score)
            .unwrap_or(INITIAL_EVAL);
        let slice = rated.get(start..end).unwrap_or(&[]);
        phases.push(PhaseReport {
            phase,
            plies: slice.len(),
            rating: rate_game(slice, starting),
        });
    }
    phases
}

fn phase_range(chart: &ChartSeries, len: usize, phase: GamePhase) -> Option<(usize, usize)> {
    let mut start = None;
    let mut end = None;
    for index in 0..len {
        if chart.phases.phase_at(index) == phase {
            start.get_or_insert(index);
            end = Some(index + 1);
        }
    }
    Some((start?, end?))
}

fn find_opening_exit(data: &MainlineData) -> Option<OpeningExit> {
    for index in 1..data.positions.len() {
        let before = data.positions.get(index - 1)?;
        let after = data.positions.get(index)?;
        if find_opening(before).is_some() && find_opening(after).is_none() {
            let ply = index - 1;
            return Some(OpeningExit {
                ply,
                move_number: u32::try_from(ply / 2 + 1).unwrap_or(u32::MAX),
            });
        }
    }
    None
}
