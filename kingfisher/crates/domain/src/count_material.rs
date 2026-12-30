//! Material balance, captured pieces and material bar selection.

use shakmaty::{Board, Chess, Color, Position};

/// Starting material for each side.
const STARTING: PieceCounts = PieceCounts {
    pawns: 8,
    knights: 2,
    bishops: 2,
    rooks: 2,
    queens: 1,
};

/// Positive piece counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PieceCounts {
    /// Pawns.
    pub pawns: u32,
    /// Knights.
    pub knights: u32,
    /// Bishops.
    pub bishops: u32,
    /// Rooks.
    pub rooks: u32,
    /// Queens.
    pub queens: u32,
}

/// Signed piece counts from White's point of view (White minus Black).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PieceDifference {
    /// Pawn difference.
    pub pawns: i32,
    /// Knight difference.
    pub knights: i32,
    /// Bishop difference.
    pub bishops: i32,
    /// Rook difference.
    pub rooks: i32,
    /// Queen difference.
    pub queens: i32,
}

/// Material score in pawn units (positive favours White).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaterialPoints(pub i32);

/// Material balance of a position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaterialBalance {
    /// White minus Black piece counts.
    pub difference: PieceDifference,
    /// Black pieces missing from the starting set.
    pub captured_by_white: PieceCounts,
    /// White pieces missing from the starting set.
    pub captured_by_black: PieceCounts,
    /// Net material score in pawn units.
    pub advantage: MaterialPoints,
}

/// Whether the bar shows current pieces or captured pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialView {
    /// Current material on the board.
    Difference,
    /// Pieces captured by the shown player.
    Captured,
}

/// Counts selected for one player's material bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaterialDisplay {
    /// Pawns to show.
    pub pawns: u32,
    /// Knights to show.
    pub knights: u32,
    /// Bishops to show.
    pub bishops: u32,
    /// Rooks to show.
    pub rooks: u32,
    /// Queens to show.
    pub queens: u32,
    /// Advantage in pawn units when the shown player is ahead.
    pub label: Option<MaterialPoints>,
}

/// Counts material and captures for the given position.
pub fn count_material(position: &Chess) -> MaterialBalance {
    let board = position.board();
    let white = counts(board, Color::White);
    let black = counts(board, Color::Black);
    let difference = PieceDifference {
        pawns: signed(white.pawns, black.pawns),
        knights: signed(white.knights, black.knights),
        bishops: signed(white.bishops, black.bishops),
        rooks: signed(white.rooks, black.rooks),
        queens: signed(white.queens, black.queens),
    };
    let advantage = MaterialPoints(
        difference.pawns
            + difference.knights * 3
            + difference.bishops * 3
            + difference.rooks * 5
            + difference.queens * 9,
    );
    MaterialBalance {
        difference,
        captured_by_white: captured(&black),
        captured_by_black: captured(&white),
        advantage,
    }
}

fn counts(board: &Board, color: Color) -> PieceCounts {
    let side = board.by_color(color);
    PieceCounts {
        pawns: board.pawns().intersect(side).count() as u32,
        knights: board.knights().intersect(side).count() as u32,
        bishops: board.bishops().intersect(side).count() as u32,
        rooks: board.rooks().intersect(side).count() as u32,
        queens: board.queens().intersect(side).count() as u32,
    }
}

fn signed(white: u32, black: u32) -> i32 {
    white as i32 - black as i32
}

fn captured(remaining: &PieceCounts) -> PieceCounts {
    PieceCounts {
        pawns: STARTING.pawns.saturating_sub(remaining.pawns),
        knights: STARTING.knights.saturating_sub(remaining.knights),
        bishops: STARTING.bishops.saturating_sub(remaining.bishops),
        rooks: STARTING.rooks.saturating_sub(remaining.rooks),
        queens: STARTING.queens.saturating_sub(remaining.queens),
    }
}

/// Selects the piece counts shown in one player's material bar.
pub fn select_material_display(
    balance: &MaterialBalance,
    player: Color,
    view: MaterialView,
) -> MaterialDisplay {
    let label = ahead(balance.advantage, player).then_some(balance.advantage);
    match view {
        MaterialView::Captured => {
            let source = match player {
                Color::White => balance.captured_by_white,
                Color::Black => balance.captured_by_black,
            };
            MaterialDisplay {
                pawns: source.pawns,
                knights: source.knights,
                bishops: source.bishops,
                rooks: source.rooks,
                queens: source.queens,
                label,
            }
        }
        MaterialView::Difference => {
            let source = balance.difference;
            MaterialDisplay {
                pawns: shown_difference(source.pawns, player),
                knights: shown_difference(source.knights, player),
                bishops: shown_difference(source.bishops, player),
                rooks: shown_difference(source.rooks, player),
                queens: shown_difference(source.queens, player),
                label,
            }
        }
    }
}

fn ahead(advantage: MaterialPoints, player: Color) -> bool {
    match player {
        Color::White => advantage.0 > 0,
        Color::Black => advantage.0 < 0,
    }
}

fn shown_difference(value: i32, player: Color) -> u32 {
    match player {
        Color::White => value.max(0) as u32,
        Color::Black => value.min(0).unsigned_abs(),
    }
}
