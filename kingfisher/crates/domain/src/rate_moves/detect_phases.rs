//! Game phase detection from a sequence of positions.

use shakmaty::{Bitboard, Chess, Position, Rank, Square};

/// Translation key for the middlegame divider.
pub const MIDDLEGAME_LABEL_KEY: &str = "Board.Analysis.Middlegame";
/// Translation key for the endgame divider.
pub const ENDGAME_LABEL_KEY: &str = "Board.Analysis.Endgame";

/// Phase of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamePhase {
    /// Opening moves.
    Opening,
    /// Middlegame.
    Middlegame,
    /// Endgame.
    Endgame,
}

impl GamePhase {
    /// Reference-line translation key; the opening has no divider.
    pub fn label_key(self) -> Option<&'static str> {
        match self {
            Self::Opening => None,
            Self::Middlegame => Some(MIDDLEGAME_LABEL_KEY),
            Self::Endgame => Some(ENDGAME_LABEL_KEY),
        }
    }
}

/// Zero-based move indices where the middlegame and endgame start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamePhases {
    /// First middlegame index.
    pub middlegame_ply: Option<usize>,
    /// First endgame index.
    pub endgame_ply: Option<usize>,
}

impl GamePhases {
    /// Phase active at a zero-based move index.
    pub fn phase_at(&self, ply: usize) -> GamePhase {
        if self.endgame_ply.is_some_and(|end| ply >= end) {
            GamePhase::Endgame
        } else if self.middlegame_ply.is_some_and(|mid| ply >= mid) {
            GamePhase::Middlegame
        } else {
            GamePhase::Opening
        }
    }

    /// Reference lines to draw, middlegame before endgame.
    pub fn markers(&self) -> Vec<PhaseMarker> {
        let mut markers = Vec::new();
        if let Some(ply) = self.middlegame_ply {
            markers.push(PhaseMarker {
                phase: GamePhase::Middlegame,
                ply,
                label_key: MIDDLEGAME_LABEL_KEY,
            });
        }
        if let Some(ply) = self.endgame_ply {
            markers.push(PhaseMarker {
                phase: GamePhase::Endgame,
                ply,
                label_key: ENDGAME_LABEL_KEY,
            });
        }
        markers
    }
}

/// One phase divider line drawn on the chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseMarker {
    /// Phase that starts here.
    pub phase: GamePhase,
    /// Zero-based chart index.
    pub ply: usize,
    /// Translation key for the divider label.
    pub label_key: &'static str,
}

/// Number of pieces that are neither pawns nor kings.
pub fn count_majors_and_minors(position: &Chess) -> usize {
    let board = position.board();
    board.knights().count()
        + board.bishops().count()
        + board.rooks().count()
        + board.queens().count()
}

/// Whether either backrank has fewer than four pieces.
pub fn has_sparse_backrank(position: &Chess) -> bool {
    let board = position.board();
    let first = Bitboard::from_rank(Rank::First);
    let last = Bitboard::from_rank(Rank::Eighth);
    let white = board.white().intersect(first).count();
    let black = board.black().intersect(last).count();
    white < 4 || black < 4
}

fn if_above(y: i32, limit: i32, value: i32) -> i32 {
    if y > limit { value } else { 0 }
}

fn if_below(y: i32, limit: i32, value: i32) -> i32 {
    if y < limit { value } else { 0 }
}

/// Mixedness contribution of one 2x2 region; `y` is one-based from rank one.
pub fn mixedness_region_score(y: i32, white: i32, black: i32) -> i32 {
    match (white, black) {
        (1, 0) => 1 + (8 - y),
        (2, 0) => if_above(y, 2, y),
        (3, 0) | (4, 0) => if_above(y, 1, y + 2),
        (0, 1) => 1 + y,
        (1, 1) => 5 + (4 - y).abs(),
        (2, 1) => 4 + (y - 1),
        (3, 1) => 5 + (y - 1),
        (0, 2) => if_below(y, 6, 8 - y),
        (1, 2) => 4 + (7 - y),
        (2, 2) => 7,
        (0, 3) => if_below(y, 7, 10 - y),
        (1, 3) => 5 + (7 - y),
        (0, 4) => if_below(y, 7, 10 - y),
        _ => 0,
    }
}

fn region_counts(white: Bitboard, black: Bitboard, x: u32, y: u32) -> (i32, i32) {
    let mut white_count = 0;
    let mut black_count = 0;
    for dy in 0..=1u32 {
        for dx in 0..=1u32 {
            let square = Square::new(x + dx + (y + dy) * 8);
            if white.contains(square) {
                white_count += 1;
            }
            if black.contains(square) {
                black_count += 1;
            }
        }
    }
    (white_count, black_count)
}

/// Total mixedness over all 49 adjacent 2x2 regions.
pub fn measure_mixedness(position: &Chess) -> i32 {
    let board = position.board();
    let white = board.white();
    let black = board.black();
    let mut total = 0;
    for y in 0..=6u32 {
        for x in 0..=6u32 {
            let (white_count, black_count) = region_counts(white, black, x, y);
            total += mixedness_region_score(y as i32 + 1, white_count, black_count);
        }
    }
    total
}

fn starts_middlegame(position: &Chess) -> bool {
    count_majors_and_minors(position) <= 10
        || has_sparse_backrank(position)
        || measure_mixedness(position) > 150
}

/// Finds the middlegame and endgame dividers in a sequence of positions.
pub fn detect_game_phases(positions: &[Chess]) -> GamePhases {
    let mut middlegame_ply = None;
    let mut endgame_ply = None;
    for (index, position) in positions.iter().enumerate() {
        if middlegame_ply.is_none() && starts_middlegame(position) {
            middlegame_ply = Some(index);
        }
        let endgame_starts = endgame_ply.is_none() && count_majors_and_minors(position) <= 6;
        if endgame_starts {
            endgame_ply = Some(index);
        }
    }
    GamePhases {
        middlegame_ply,
        endgame_ply,
    }
}
