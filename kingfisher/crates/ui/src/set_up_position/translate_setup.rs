//! Translated texts, piece labels and validation messages of the setup view.

use gpui::SharedString;
use kingfisher_app::set_up_position::{FenError, SetupIssue};
use kingfisher_domain::set_up_position::{FenProblem, PositionProblem};
use shakmaty::{Color, Piece, Role, Square};

use crate::enter_move::square_name;
use crate::translate_text::{Language, tr, tr_args};

/// Palette order: white pieces, black pieces and the eraser.
pub(super) const PALETTE: [Option<Piece>; 13] = [
    Some(piece(Color::White, Role::King)),
    Some(piece(Color::White, Role::Queen)),
    Some(piece(Color::White, Role::Rook)),
    Some(piece(Color::White, Role::Bishop)),
    Some(piece(Color::White, Role::Knight)),
    Some(piece(Color::White, Role::Pawn)),
    Some(piece(Color::Black, Role::King)),
    Some(piece(Color::Black, Role::Queen)),
    Some(piece(Color::Black, Role::Rook)),
    Some(piece(Color::Black, Role::Bishop)),
    Some(piece(Color::Black, Role::Knight)),
    Some(piece(Color::Black, Role::Pawn)),
    None,
];

const fn piece(color: Color, role: Role) -> Piece {
    Piece { color, role }
}

/// Finds the palette index of a brush value.
pub(super) fn palette_index(brush: Option<Piece>) -> usize {
    PALETTE
        .iter()
        .position(|item| *item == brush)
        .unwrap_or(PALETTE.len().saturating_sub(1))
}

/// Accessible label of one palette entry.
pub(super) fn palette_label(language: Language, piece: Option<Piece>) -> String {
    match piece {
        None => tr!(language, "setup.erase").to_owned(),
        Some(piece) => tr_args!(
            language,
            "setup.piece_label",
            "piece" => piece_text(language, piece)
        ),
    }
}

/// Localized piece name.
pub(super) fn piece_text(language: Language, piece: Piece) -> &'static str {
    match (piece.color, piece.role) {
        (Color::White, Role::Pawn) => tr!(language, "board.piece.white_pawn"),
        (Color::White, Role::Knight) => tr!(language, "board.piece.white_knight"),
        (Color::White, Role::Bishop) => tr!(language, "board.piece.white_bishop"),
        (Color::White, Role::Rook) => tr!(language, "board.piece.white_rook"),
        (Color::White, Role::Queen) => tr!(language, "board.piece.white_queen"),
        (Color::White, Role::King) => tr!(language, "board.piece.white_king"),
        (Color::Black, Role::Pawn) => tr!(language, "board.piece.black_pawn"),
        (Color::Black, Role::Knight) => tr!(language, "board.piece.black_knight"),
        (Color::Black, Role::Bishop) => tr!(language, "board.piece.black_bishop"),
        (Color::Black, Role::Rook) => tr!(language, "board.piece.black_rook"),
        (Color::Black, Role::Queen) => tr!(language, "board.piece.black_queen"),
        (Color::Black, Role::King) => tr!(language, "board.piece.black_king"),
    }
}

/// Accessible description of the keyboard cursor square.
pub(super) fn describe_cursor(language: Language, piece: Option<Piece>, square: Square) -> String {
    let piece = piece.map_or_else(
        || tr!(language, "board.piece.empty").to_owned(),
        |piece| piece_text(language, piece).to_owned(),
    );
    tr_args!(
        language,
        "board.square",
        "square" => square_name(square),
        "piece" => piece
    )
}

/// Piece palette letter used in stable element ids.
pub(super) fn piece_letter(piece: Piece) -> char {
    crate::draw_board::piece_letter(piece)
}

/// Localized label for a side to move button.
pub(super) fn side_label(language: Language, color: Color) -> &'static str {
    match color {
        Color::White => tr!(language, "setup.white"),
        Color::Black => tr!(language, "setup.black"),
    }
}

/// Localized label for one castling right.
pub(super) fn castle_label(language: Language, color: Color, king_side: bool) -> &'static str {
    match (color, king_side) {
        (Color::White, true) => tr!(language, "setup.castle.white_king"),
        (Color::White, false) => tr!(language, "setup.castle.white_queen"),
        (Color::Black, true) => tr!(language, "setup.castle.black_king"),
        (Color::Black, false) => tr!(language, "setup.castle.black_queen"),
    }
}

/// Text shown for an en passant target value.
pub(super) fn en_passant_label(square: Option<Square>) -> SharedString {
    match square {
        None => SharedString::from("-"),
        Some(square) => SharedString::from(square_name(square)),
    }
}

/// Translated validation reason for one issue.
pub(super) fn issue_text(language: Language, issue: &SetupIssue) -> String {
    match issue {
        SetupIssue::InvalidHalfmove => tr!(language, "setup.issue.halfmove").to_owned(),
        SetupIssue::InvalidFullmove => tr!(language, "setup.issue.fullmove").to_owned(),
        SetupIssue::Position(problem) => position_text(language, *problem).to_owned(),
    }
}

/// Translated reason for a FEN field failure.
pub(super) fn fen_error_text(language: Language, error: &FenError) -> String {
    match error {
        FenError::Syntax(problem) => fen_problem_text(language, *problem).to_owned(),
        FenError::Illegal(problems) => problems
            .iter()
            .map(|problem| position_text(language, *problem))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn fen_problem_text(language: Language, problem: FenProblem) -> &'static str {
    match problem {
        FenProblem::InvalidFen => tr!(language, "setup.fen.invalid"),
        FenProblem::InvalidBoard => tr!(language, "setup.fen.board"),
        FenProblem::InvalidPocket => tr!(language, "setup.fen.pocket"),
        FenProblem::InvalidTurn => tr!(language, "setup.fen.turn"),
        FenProblem::InvalidCastling => tr!(language, "setup.fen.castling"),
        FenProblem::InvalidEnPassantSquare => tr!(language, "setup.fen.en_passant"),
        FenProblem::InvalidHalfmoveClock => tr!(language, "setup.fen.halfmove"),
        FenProblem::InvalidFullmoves => tr!(language, "setup.fen.fullmove"),
    }
}

fn position_text(language: Language, problem: PositionProblem) -> &'static str {
    match problem {
        PositionProblem::EmptyBoard => tr!(language, "setup.problem.empty"),
        PositionProblem::MissingKing => tr!(language, "setup.problem.missing_king"),
        PositionProblem::TooManyKings => tr!(language, "setup.problem.too_many_kings"),
        PositionProblem::PawnsOnBackrank => tr!(language, "setup.problem.pawns"),
        PositionProblem::InvalidCastlingRights => tr!(language, "setup.problem.castling"),
        PositionProblem::InvalidEnPassantSquare => tr!(language, "setup.problem.en_passant"),
        PositionProblem::OppositeCheckInCheck => tr!(language, "setup.problem.opposite_check"),
        PositionProblem::ImpossibleCheck => tr!(language, "setup.problem.impossible_check"),
        PositionProblem::TooMuchMaterial => tr!(language, "setup.problem.material"),
        PositionProblem::Variant => tr!(language, "setup.problem.variant"),
    }
}
