//! Translated outcomes and reasons of finished games.

use kingfisher_app::play_engine::{DrawReason, GameResult, WinReason};

use crate::translate_text::{Language, tr};

/// The translated outcome of a finished game.
pub(crate) fn result_outcome_text(language: Language, result: GameResult) -> &'static str {
    match result {
        GameResult::WhiteWins(_) => tr!(language, "play.result.white_wins"),
        GameResult::BlackWins(_) => tr!(language, "play.result.black_wins"),
        GameResult::Draw(_) => tr!(language, "play.result.draw"),
        GameResult::Aborted => tr!(language, "play.result.aborted"),
    }
}

/// The translated reason of a finished game.
pub(crate) fn result_reason_text(language: Language, result: GameResult) -> &'static str {
    match result {
        GameResult::WhiteWins(reason) | GameResult::BlackWins(reason) => {
            win_reason_text(language, reason)
        }
        GameResult::Draw(reason) => draw_reason_text(language, reason),
        GameResult::Aborted => tr!(language, "play.reason.aborted_detail"),
    }
}

fn win_reason_text(language: Language, reason: WinReason) -> &'static str {
    match reason {
        WinReason::Checkmate => tr!(language, "play.reason.checkmate"),
        WinReason::Timeout => tr!(language, "play.reason.timeout"),
        WinReason::Resignation => tr!(language, "play.reason.resignation"),
        WinReason::Abandonment => tr!(language, "play.reason.abandonment"),
        WinReason::IllegalMove => tr!(language, "play.reason.illegal_move"),
    }
}

pub(crate) fn draw_reason_text(language: Language, reason: DrawReason) -> &'static str {
    match reason {
        DrawReason::Stalemate => tr!(language, "play.reason.stalemate"),
        DrawReason::InsufficientMaterial => tr!(language, "play.reason.insufficient_material"),
        DrawReason::ThreefoldRepetition => tr!(language, "play.reason.threefold"),
        DrawReason::FivefoldRepetition => tr!(language, "play.reason.fivefold"),
        DrawReason::FiftyMoveRule => tr!(language, "play.reason.fifty"),
        DrawReason::SeventyFiveMoveRule => tr!(language, "play.reason.seventy_five"),
        DrawReason::Agreement => tr!(language, "play.reason.agreement"),
        DrawReason::TimeoutCannotMate => tr!(language, "play.reason.timeout_cannot_mate"),
    }
}
