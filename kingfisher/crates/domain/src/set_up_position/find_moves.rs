//! En passant squares that are possible for the current board and turn.

use shakmaty::{Color, File, Piece, Rank, Role, Square};

use super::SetupPosition;

impl SetupPosition {
    /// All en passant target squares a double pawn push could have left here.
    pub fn possible_en_passant(&self) -> Vec<Square> {
        let (pawn_rank, target_rank, origin_rank) = match self.turn {
            Color::White => (Rank::Fifth, Rank::Sixth, Rank::Seventh),
            Color::Black => (Rank::Fourth, Rank::Third, Rank::Second),
        };
        let pawn = Piece {
            color: !self.turn,
            role: Role::Pawn,
        };
        let mut options = Vec::new();
        for file in File::ALL {
            let from_pawn = Square::from_coords(file, pawn_rank);
            let target = Square::from_coords(file, target_rank);
            let origin = Square::from_coords(file, origin_rank);
            let fits = self.board.piece_at(from_pawn) == Some(pawn)
                && self.board.piece_at(target).is_none()
                && self.board.piece_at(origin).is_none();
            if fits {
                options.push(target);
            }
        }
        options
    }

    /// Sets the en passant target only when `-` or a possible square was chosen.
    pub fn set_en_passant(&mut self, square: Option<Square>) {
        if square.is_none_or(|square| self.possible_en_passant().contains(&square)) {
            self.ep_square = square;
        }
    }

    /// Sets an en passant square while loading a FEN, before validation.
    pub fn set_en_passant_raw(&mut self, square: Option<Square>) {
        self.ep_square = square;
    }

    pub(super) fn prune_en_passant(&mut self) {
        if self
            .ep_square
            .is_some_and(|square| !self.possible_en_passant().contains(&square))
        {
            self.ep_square = None;
        }
    }
}
