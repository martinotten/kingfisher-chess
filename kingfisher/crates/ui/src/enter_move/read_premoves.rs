//! Moves a person enters in advance, while the other side still thinks.
//!
//! Nobody knows the position they will be played in. So a piece may go wherever its way of
//! moving allows on an empty board, also onto a square its own side holds now: the other side
//! may capture there first. Whether the move is legal is decided when its turn comes.

use shakmaty::{
    CastlingSide, Chess, Move, Piece, Position, Role, Square, attacks, bitboard::Bitboard,
};

use super::read_legal_moves::castle_king_destination;
use super::resolve_intent::{Intent, MoveMachine, Premove};

/// Where the waiting side's piece on `from` may go in advance.
pub(super) fn premove_targets(position: &Chess, from: Square) -> Vec<Square> {
    let Some(piece) = position.board().piece_at(from) else {
        return Vec::new();
    };
    if piece.color == position.turn() {
        return Vec::new();
    }
    let mut targets = attacks::attacks(from, piece, Bitboard::EMPTY);
    match piece.role {
        Role::Pawn => targets |= pawn_pushes(from, piece),
        Role::King => targets |= castling_targets(position, from, piece),
        _ => {}
    }
    targets.into_iter().collect()
}

fn pawn_pushes(from: Square, piece: Piece) -> Bitboard {
    let step = piece.color.fold_wb(8, -8);
    let start = piece
        .color
        .fold_wb(shakmaty::Rank::Second, shakmaty::Rank::Seventh);
    let single = from.offset(step);
    let double = single.filter(|_| from.rank() == start);
    single
        .into_iter()
        .chain(double.and_then(|square| square.offset(step)))
        .collect()
}

fn castling_targets(position: &Chess, from: Square, king: Piece) -> Bitboard {
    let sides = [CastlingSide::KingSide, CastlingSide::QueenSide];
    let rooks = sides
        .into_iter()
        .filter_map(|side| Some((side, position.castles().rook(king.color, side)?)));
    rooks
        .flat_map(|(side, rook)| [side.king_to(king.color), rook])
        .filter(|target| *target != from)
        .collect()
}

/// The position as if the waiting side had the move, to read what it types.
fn waiting_side_to_move(position: &Chess) -> Option<Chess> {
    position.clone().swap_turn().ok()
}

fn last_rank_promotion(position: &Chess, from: Square, to: Square) -> Option<Role> {
    let piece = position.board().piece_at(from)?;
    let last = piece
        .color
        .fold_wb(shakmaty::Rank::Eighth, shakmaty::Rank::First);
    (piece.role == Role::Pawn && to.rank() == last).then_some(Role::Queen)
}

impl MoveMachine {
    /// The premove from `from` to `to`, when the piece can move like that.
    pub(super) fn premove(&self, from: Square, to: Square) -> Option<Intent> {
        let reachable = premove_targets(&self.position, from).contains(&to);
        let promotion = last_rank_promotion(&self.position, from, to);
        reachable.then(|| Intent::QueuePremove(Premove::new(from, to, promotion)))
    }

    /// The position and its moves that typed text is read against.
    pub(super) fn typing_position(&self) -> Option<(Chess, Vec<Move>)> {
        if !self.allow_premove {
            return Some((self.position.clone(), self.legal_moves.clone()));
        }
        let position = waiting_side_to_move(&self.position)?;
        let moves = position.legal_moves().into_iter().collect();
        Some((position, moves))
    }

    /// What a completely typed move means now.
    pub(super) fn typed_intent(&self, chosen: Move) -> Intent {
        match chosen.from() {
            Some(from) if self.allow_premove => {
                let to = castle_king_destination(chosen).unwrap_or_else(|| chosen.to());
                Intent::QueuePremove(Premove::new(from, to, chosen.promotion()))
            }
            _ => Intent::Move(chosen),
        }
    }

    /// Goes on in the position after the other side moved. A piece the person holds stays in
    /// the hand as long as it still stands there, and so does a half typed move.
    pub(super) fn follow_position(&mut self, next: &Chess) {
        let piece = |position: &Chess, square| position.board().piece_at(square);
        let stays = |square: &Square| {
            let held = piece(&self.position, *square);
            held.is_some_and(|held| held.color == next.turn()) && held == piece(next, *square)
        };
        let selected = self.selected.filter(stays);
        let pressed = self.pressed.filter(stays);
        if !self.allow_premove {
            self.set_position(next);
            return;
        }
        let (dragging, drag_target) = (self.dragging, self.drag_target);
        let (cursor_mode, typed) = (self.cursor_mode, std::mem::take(&mut self.typed));
        self.set_position(next);
        self.selected = selected;
        self.pressed = pressed;
        self.dragging = dragging && pressed.is_some();
        self.drag_target = drag_target.filter(|_| pressed.is_some());
        self.cursor_mode = cursor_mode;
        self.typed = typed;
    }
}
