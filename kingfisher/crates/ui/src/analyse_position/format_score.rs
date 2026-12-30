//! Formatting scores, speeds and principal variations.

use kingfisher_app::analyse_position::AnalysisSnapshot;
use kingfisher_domain::position_score::Score;
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Move, Position};

use crate::translate_text::{Language, format_number, tr_args};

/// One clickable move of a principal variation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LineToken {
    /// Visible SAN with its move number where the line needs one.
    pub label: String,
    /// All moves of the line up to and including this move.
    pub moves: Vec<Move>,
}

/// Formats a White-perspective score as a short visible number or mate.
pub(super) fn format_score(language: Language, score: Option<Score>) -> String {
    let Some(score) = score else {
        return "—".to_owned();
    };
    match score {
        Score::Centipawns(cp) => format_centipawns(language, cp),
        Score::Mate(0) => format_centipawns(language, 0),
        Score::Mate(mate) if mate > 0 => format!("M{mate}"),
        Score::Mate(mate) => format!("-M{}", mate.abs()),
    }
}

/// Resolves an ambiguous mate zero when the shown position is checkmate.
pub(super) fn score_for_position(score: Score, position: &Chess) -> Score {
    if position.is_checkmate() {
        score.resolve_mate_zero(position.turn())
    } else {
        score
    }
}

fn format_centipawns(language: Language, cp: i32) -> String {
    let pawns = f64::from(cp) / 100.0;
    if cp > 0 {
        format!("+{}", format_number(language, pawns, 2))
    } else if cp < 0 {
        format!("-{}", format_number(language, pawns.abs(), 2))
    } else {
        format_number(language, 0.0, 2)
    }
}

/// Builds the accessible evaluation text.
pub(super) fn score_aria(language: Language, score: Option<Score>) -> String {
    let value = format_score(language, score);
    tr_args!(language, "analysis.score.value", "score" => value)
}

/// The first score of the best enabled engine that already has lines.
pub fn top_score(snapshot: &AnalysisSnapshot) -> Option<Score> {
    snapshot
        .engines
        .iter()
        .filter(|engine| engine.enabled)
        .find_map(|engine| {
            engine
                .lines
                .lines()
                .first()
                .map(|line| score_for_position(line.score, &snapshot.position))
        })
}

/// Compact nodes-per-second text with a fixed layout.
pub(super) fn format_speed(language: Language, nps: u64) -> String {
    let compact = if nps >= 1_000_000 {
        format!("{}M", format_number(language, nps as f64 / 1_000_000.0, 1))
    } else if nps >= 1_000 {
        format!("{}k", format_number(language, nps as f64 / 1_000.0, 1))
    } else {
        format_number(language, nps as f64, 0)
    };
    tr_args!(language, "analysis.speed.value", "speed" => compact)
}

/// Converts a principal variation into numbered, clickable SAN tokens.
pub(super) fn build_line_tokens(start: &Chess, pv: &[Move]) -> Vec<LineToken> {
    let mut position = start.clone();
    let mut prefix = Vec::new();
    let mut tokens = Vec::new();
    for mv in pv {
        let Ok(next) = position.clone().play(*mv) else {
            break;
        };
        let san = SanPlus::from_move(position.clone(), *mv).to_string();
        let number = position.fullmoves().get();
        let label = match (position.turn(), tokens.is_empty()) {
            (shakmaty::Color::White, _) => format!("{number}. {san}"),
            (shakmaty::Color::Black, true) => format!("{number}... {san}"),
            (shakmaty::Color::Black, false) => san,
        };
        prefix.push(*mv);
        tokens.push(LineToken {
            label,
            moves: prefix.clone(),
        });
        position = next;
    }
    tokens
}
