//! Piece and field edits of a setup position.

use shakmaty::{Castles, CastlingMode, Color, Piece, Square};

use super::SetupPosition;

impl SetupPosition {
    /// Places or removes a piece and drops rights and en passant that no
    /// longer fit the board.
    pub fn set_piece(&mut self, square: Square, piece: Option<Piece>) {
        match piece {
            Some(piece) => self.board.set_piece_at(square, piece),
            None => {
                self.board.discard_piece_at(square);
            }
        }
        self.prune_after_edit();
    }

    /// Moves the piece on `from` to `to`, or removes it when `to` is `None`.
    pub fn move_piece(&mut self, from: Square, to: Option<Square>) {
        let Some(piece) = self.board.piece_at(from) else {
            return;
        };
        if to == Some(from) {
            return;
        }
        self.board.discard_piece_at(from);
        if let Some(to) = to {
            self.board.set_piece_at(to, piece);
        }
        self.prune_after_edit();
    }

    /// Empties the board and resets side, rights, en passant and clocks.
    pub fn clear(&mut self) {
        *self = Self::empty();
    }

    /// Restores the ordinary initial position.
    pub fn reset_to_start(&mut self) {
        *self = Self::new();
    }

    /// Sets the side to move, clearing an en passant square that no longer fits.
    pub fn set_turn(&mut self, turn: Color) {
        self.turn = turn;
        self.prune_en_passant();
    }

    /// Sets the halfmove clock.
    pub fn set_halfmoves(&mut self, halfmoves: u32) {
        self.halfmoves = halfmoves;
    }

    /// Sets the fullmove number.
    pub fn set_fullmoves(&mut self, fullmoves: u32) {
        self.fullmoves = fullmoves;
    }

    /// Toggles a castling right when its king and rook stand on the backrank.
    pub fn toggle_castling(&mut self, color: Color, side: shakmaty::CastlingSide) {
        let Some(rook) = self.castling_rook(color, side) else {
            return;
        };
        self.castling_rights.toggle(rook);
        self.update_castling_mode();
    }

    fn update_castling_mode(&mut self) {
        if self.castling_mode != CastlingMode::Standard {
            return;
        }
        let standard = Castles::from_setup(&self.to_setup(), CastlingMode::Standard);
        let fits = standard.is_ok_and(|castles| castles.castling_rights() == self.castling_rights);
        if !fits {
            self.castling_mode = CastlingMode::Chess960;
        }
    }

    fn prune_after_edit(&mut self) {
        let castles = match Castles::from_setup(&self.to_setup(), self.castling_mode) {
            Ok(castles) => castles.castling_rights(),
            Err(castles) => castles.castling_rights(),
        };
        self.castling_rights = castles;
        self.prune_en_passant();
    }
}
