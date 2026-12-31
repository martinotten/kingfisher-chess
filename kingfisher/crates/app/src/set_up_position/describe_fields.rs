//! Building the snapshot and judging the editable fields.

use kingfisher_domain::set_up_position::SetupPosition;
use shakmaty::{CastlingSide, Color};

use super::describe_snapshot::{CastlingSlot, SetupIssue, SetupSnapshot};
use super::run_flow::SetupPositionFlow;

pub(super) const CASTLING_SLOTS: [(Color, CastlingSide); 4] = [
    (Color::White, CastlingSide::KingSide),
    (Color::White, CastlingSide::QueenSide),
    (Color::Black, CastlingSide::KingSide),
    (Color::Black, CastlingSide::QueenSide),
];

pub(super) fn parse_count(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<u32>().ok()
}

pub(super) fn valid_fullmove(text: &str) -> bool {
    parse_count(text).is_some_and(|value| value > 0)
}

impl SetupPositionFlow {
    pub(super) fn issues(&self) -> Vec<SetupIssue> {
        let mut issues = Vec::new();
        if parse_count(&self.halfmove_text).is_none() {
            issues.push(SetupIssue::InvalidHalfmove);
        }
        if !valid_fullmove(&self.fullmove_text) {
            issues.push(SetupIssue::InvalidFullmove);
        }
        issues.extend(
            self.position
                .problems()
                .into_iter()
                .map(SetupIssue::Position),
        );
        issues
    }

    pub(super) fn can_apply(&self) -> bool {
        self.fen_error.is_none() && self.issues().is_empty()
    }

    /// Describes the complete visible state for the view.
    pub fn snapshot(&self) -> SetupSnapshot {
        let issues = self.issues();
        let can_apply = self.fen_error.is_none() && issues.is_empty();
        SetupSnapshot {
            mode: self.mode,
            fen: self.position.fen(),
            fen_text: self.fen_text.clone(),
            fen_error: self.fen_error.clone(),
            halfmove_text: self.halfmove_text.clone(),
            fullmove_text: self.fullmove_text.clone(),
            position: self.position.clone(),
            brush: self.brush,
            flipped: self.flipped,
            castling: castling_slots(&self.position),
            ep_square: self.position.ep_square(),
            ep_options: en_passant_options(&self.position),
            issues,
            can_apply,
            confirm_apply: self.confirm_apply,
        }
    }
}

fn castling_slots(position: &SetupPosition) -> [CastlingSlot; 4] {
    CASTLING_SLOTS.map(|(color, side)| {
        let rook = position.castling_rook(color, side);
        CastlingSlot {
            color,
            side,
            rook,
            enabled: position.has_castling_right(color, side),
        }
    })
}

fn en_passant_options(position: &SetupPosition) -> Vec<Option<shakmaty::Square>> {
    let mut options = vec![None];
    options.extend(position.possible_en_passant().into_iter().map(Some));
    options
}
