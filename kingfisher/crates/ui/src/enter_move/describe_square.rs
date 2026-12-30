//! Accessible square announcements such as "e4, white pawn".

use shakmaty::{Chess, Color, Piece, Position, Role, Square};

use crate::translate_text::{Language, tr, tr_args};

/// The coordinate name of a square, such as `e4`.
pub fn square_name(square: Square) -> String {
    let raw = u8::from(square);
    let file = (b'a' + raw % 8) as char;
    let rank = raw / 8 + 1;
    format!("{file}{rank}")
}

fn translated_piece(language: Language, piece: Option<Piece>) -> &'static str {
    match piece.map(|piece| (piece.color, piece.role)) {
        None => tr!(language, "board.piece.empty"),
        Some((Color::White, Role::Pawn)) => tr!(language, "board.piece.white_pawn"),
        Some((Color::White, Role::Knight)) => tr!(language, "board.piece.white_knight"),
        Some((Color::White, Role::Bishop)) => tr!(language, "board.piece.white_bishop"),
        Some((Color::White, Role::Rook)) => tr!(language, "board.piece.white_rook"),
        Some((Color::White, Role::Queen)) => tr!(language, "board.piece.white_queen"),
        Some((Color::White, Role::King)) => tr!(language, "board.piece.white_king"),
        Some((Color::Black, Role::Pawn)) => tr!(language, "board.piece.black_pawn"),
        Some((Color::Black, Role::Knight)) => tr!(language, "board.piece.black_knight"),
        Some((Color::Black, Role::Bishop)) => tr!(language, "board.piece.black_bishop"),
        Some((Color::Black, Role::Rook)) => tr!(language, "board.piece.black_rook"),
        Some((Color::Black, Role::Queen)) => tr!(language, "board.piece.black_queen"),
        Some((Color::Black, Role::King)) => tr!(language, "board.piece.black_king"),
    }
}

fn is_check_square(position: &Chess, square: Square) -> bool {
    position.is_check() && position.board().king_of(position.turn()) == Some(square)
}

/// Describes a square and its piece for screen readers.
pub fn describe_square(position: &Chess, square: Square, language: Language) -> String {
    let piece = position.board().piece_at(square);
    let name = square_name(square);
    let piece_text = translated_piece(language, piece);
    if is_check_square(position, square) {
        tr_args!(
            language,
            "board.square_check",
            "square" => name,
            "piece" => piece_text
        )
    } else {
        tr_args!(
            language,
            "board.square",
            "square" => name,
            "piece" => piece_text
        )
    }
}
