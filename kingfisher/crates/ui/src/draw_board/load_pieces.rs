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
    images: Vec<(char, Arc<Image>)>,
}

static CACHE: OnceLock<Cache> = OnceLock::new();

fn cache() -> &'static Cache {
    CACHE.get_or_init(|| Cache {
        images: PIECES
            .iter()
            .map(|(letter, bytes)| {
                let image = Image::from_bytes(ImageFormat::Svg, bytes.to_vec());
                (*letter, Arc::new(image))
            })
            .collect(),
    })
}

/// The FEN letter for a shakmaty piece.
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
pub fn piece_image(piece: Piece) -> Option<Arc<Image>> {
    let letter = piece_letter(piece);
    cache()
        .images
        .iter()
        .find(|(key, _)| *key == letter)
        .map(|(_, image)| Arc::clone(image))
}
