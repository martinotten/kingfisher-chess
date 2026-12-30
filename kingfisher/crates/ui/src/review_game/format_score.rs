//! Formatting review scores, accuracy, loss and phase names.

use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::GamePhase;

use crate::translate_text::{Language, format_number, tr, tr_args};

/// Formats a White-perspective score as a signed pawn value or mate.
pub(super) fn format_score(language: Language, score: Option<Score>) -> String {
    let Some(score) = score else {
        return "—".to_owned();
    };
    match score {
        Score::Centipawns(cp) => format_centipawns(language, cp),
        Score::Mate(0) => format_centipawns(language, 0),
        Score::Mate(mate @ 1..) => format!("M{mate}"),
        Score::Mate(mate) => format!("-M{}", mate.abs()),
    }
}

fn format_centipawns(language: Language, cp: i32) -> String {
    let value = f64::from(cp) / 100.0;
    if cp > 0 {
        format!("+{}", format_number(language, value, 2))
    } else if cp < 0 {
        format!("-{}", format_number(language, value.abs(), 2))
    } else {
        format_number(language, 0.0, 2)
    }
}

/// Formats an accuracy percentage for display.
pub(super) fn format_accuracy(language: Language, value: f64) -> String {
    let number = format_number(language, value, 1);
    tr_args!(language, "review.accuracy.value", "value" => number)
}

/// Formats average centipawn loss in pawn units.
pub(super) fn format_loss(language: Language, centipawns: f64) -> String {
    format_number(language, centipawns / 100.0, 2)
}

/// Translates a game phase name.
pub(super) fn phase_name(language: Language, phase: GamePhase) -> &'static str {
    match phase {
        GamePhase::Opening => tr!(language, "review.phase.opening"),
        GamePhase::Middlegame => tr!(language, "review.phase.middlegame"),
        GamePhase::Endgame => tr!(language, "review.phase.endgame"),
    }
}
