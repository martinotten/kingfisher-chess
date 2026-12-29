//! Embedded Cburnett piece images, decoded once into GPUI image assets.

use std::sync::{Arc, OnceLock};

use gpui::{Image, ImageFormat};
use shakmaty::Piece;

const WHITE_KING: &[u8] = include_bytes!("../../assets/cburnett/wK.svg");
const WHITE_QUEEN: &[u8] = include_bytes!("../../assets/cburnett/wQ.svg");
const WHITE_ROOK: &[u8] = include_bytes!("../../assets/cburnett/wR.svg");
const WHITE_BISHOP: &[u8] = include_bytes!("../../assets/cburnett/wB.svg");
const WHITE_KNIGHT: &[u8] = include_bytes!("../../assets/cburnett/wN.svg");
const WHITE_PAWN: &[u8] = include_bytes!("../../assets/cburnett/wP.svg");
const BLACK_KING: &[u8] = include_bytes!("../../assets/cburnett/bK.svg");
const BLACK_QUEEN: &[u8] = include_bytes!("../../assets/cburnett/bQ.svg");
const BLACK_ROOK: &[u8] = include_bytes!("../../assets/cburnett/bR.svg");
const BLACK_BISHOP: &[u8] = include_bytes!("../../assets/cburnett/bB.svg");
const BLACK_KNIGHT: &[u8] = include_bytes!("../../assets/cburnett/bN.svg");
const BLACK_PAWN: &[u8] = include_bytes!("../../assets/cburnett/bP.svg");

/// All twelve piece assets, keyed by their FEN letter.
#[cfg(test)]
pub(crate) const PIECES: [(char, &[u8]); 12] = [
    ('K', WHITE_KING),
    ('Q', WHITE_QUEEN),
    ('R', WHITE_ROOK),
    ('B', WHITE_BISHOP),
    ('N', WHITE_KNIGHT),
    ('P', WHITE_PAWN),
    ('k', BLACK_KING),
    ('q', BLACK_QUEEN),
    ('r', BLACK_ROOK),
    ('b', BLACK_BISHOP),
    ('n', BLACK_KNIGHT),
    ('p', BLACK_PAWN),
];

struct Cache {
    white_king: Arc<Image>,
    white_queen: Arc<Image>,
    white_rook: Arc<Image>,
    white_bishop: Arc<Image>,
    white_knight: Arc<Image>,
    white_pawn: Arc<Image>,
    black_king: Arc<Image>,
    black_queen: Arc<Image>,
    black_rook: Arc<Image>,
    black_bishop: Arc<Image>,
    black_knight: Arc<Image>,
    black_pawn: Arc<Image>,
}

static CACHE: OnceLock<Cache> = OnceLock::new();

fn image(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()))
}

fn cache() -> &'static Cache {
    CACHE.get_or_init(|| Cache {
        white_king: image(WHITE_KING),
        white_queen: image(WHITE_QUEEN),
        white_rook: image(WHITE_ROOK),
        white_bishop: image(WHITE_BISHOP),
        white_knight: image(WHITE_KNIGHT),
        white_pawn: image(WHITE_PAWN),
        black_king: image(BLACK_KING),
        black_queen: image(BLACK_QUEEN),
        black_rook: image(BLACK_ROOK),
        black_bishop: image(BLACK_BISHOP),
        black_knight: image(BLACK_KNIGHT),
        black_pawn: image(BLACK_PAWN),
    })
}

/// The letter for a piece.
pub fn piece_letter(piece: Piece) -> char {
    let letter = match piece.role {
        shakmaty::Role::Pawn => 'p',
        shakmaty::Role::Knight => 'n',
        shakmaty::Role::Bishop => 'b',
        shakmaty::Role::Rook => 'r',
        shakmaty::Role::Queen => 'q',
        shakmaty::Role::King => 'k',
    };
    if piece.color == shakmaty::Color::White {
        letter.to_ascii_uppercase()
    } else {
        letter
    }
}

/// The cached GPUI image for a piece.
pub fn piece_image(piece: Piece) -> Arc<Image> {
    let cache = cache();
    match (piece.color, piece.role) {
        (shakmaty::Color::White, shakmaty::Role::King) => Arc::clone(&cache.white_king),
        (shakmaty::Color::White, shakmaty::Role::Queen) => Arc::clone(&cache.white_queen),
        (shakmaty::Color::White, shakmaty::Role::Rook) => Arc::clone(&cache.white_rook),
        (shakmaty::Color::White, shakmaty::Role::Bishop) => Arc::clone(&cache.white_bishop),
        (shakmaty::Color::White, shakmaty::Role::Knight) => Arc::clone(&cache.white_knight),
        (shakmaty::Color::White, shakmaty::Role::Pawn) => Arc::clone(&cache.white_pawn),
        (shakmaty::Color::Black, shakmaty::Role::King) => Arc::clone(&cache.black_king),
        (shakmaty::Color::Black, shakmaty::Role::Queen) => Arc::clone(&cache.black_queen),
        (shakmaty::Color::Black, shakmaty::Role::Rook) => Arc::clone(&cache.black_rook),
        (shakmaty::Color::Black, shakmaty::Role::Bishop) => Arc::clone(&cache.black_bishop),
        (shakmaty::Color::Black, shakmaty::Role::Knight) => Arc::clone(&cache.black_knight),
        (shakmaty::Color::Black, shakmaty::Role::Pawn) => Arc::clone(&cache.black_pawn),
    }
}
