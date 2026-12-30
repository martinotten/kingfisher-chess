//! Builds the typed game report and partial progress from position analyses.

use std::collections::BTreeMap;

use kingfisher_domain::edit_tree::{Applied, Edit, Editor, Revision};
use kingfisher_domain::game_tree::{Glyph, NodeId};
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::{
    Accuracy, Centipawns, ChartMode, ChartSeries, GamePhase, GamePhases, GameRating, MoveQuality,
    RatedMove, build_chart_series,
};
use shakmaty::Color;

use super::describe_review::ReviewRequest;
use super::error::ReviewError;
use super::read_engine_lines::PositionEvaluation;
use super::read_mainline::MainlineData;

mod collect_partial;
mod compute_ratings;
mod evaluate_move;

pub(super) use self::collect_partial::PartialTracker;
pub(super) use self::evaluate_move::{find_opening_exit, needs_searchmoves};

use self::compute_ratings::{aggregate_rating, build_phases};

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
    /// Creates an empty report for a tree revision.
    pub fn empty(revision: Revision) -> Self {
        Self {
            revision,
            rating: GameRating::default(),
            phases: Vec::new(),
            chart: ChartSeries {
                mode: ChartMode::Cp,
                points: Vec::new(),
                phases: GamePhases::default(),
                gradient_offset: 0.0,
            },
            opening_left: None,
            moves: Vec::new(),
            edits: Vec::new(),
        }
    }

    /// Attaches report edits to the report.
    pub fn with_edits(mut self, edits: Vec<Edit>) -> Self {
        self.edits = edits;
        self
    }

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

pub(super) fn prepare_moves(
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
) -> (Vec<MoveReport>, Vec<Vec<Glyph>>) {
    let count = data.move_count();
    let mut moves = Vec::with_capacity(count);
    let mut glyphs: Vec<Vec<Glyph>> = Vec::with_capacity(count);
    for index in 0..count {
        let report = evaluate_move::describe_move(data, analyses, index);
        glyphs.push(
            report
                .quality
                .map(|quality| vec![quality.glyph()])
                .unwrap_or_default(),
        );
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
    let rated = build_rated(data, analyses, &moves, &glyphs);
    let rating = aggregate_rating(&moves);
    let chart = build_chart_series(&rated, ChartMode::Cp);
    let phases = build_phases(&moves, &chart);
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
