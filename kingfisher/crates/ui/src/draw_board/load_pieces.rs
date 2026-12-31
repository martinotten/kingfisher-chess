//! Embedded piece images, turned into GPUI image assets when a set is first drawn.

use std::sync::{Arc, OnceLock};

use gpui::{Image, ImageFormat};
use shakmaty::{ByColor, ByRole, Piece};

use super::choose_pieces::PieceSet;

type Images = ByColor<ByRole<Arc<Image>>>;

fn image(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()))
}

macro_rules! side_images {
    ($set:literal, $color:literal) => {
        ByRole {
            pawn: image(include_bytes!(concat!(
                "../../assets/",
                $set,
                "/",
                $color,
                "P.svg"
            ))),
            knight: image(include_bytes!(concat!(
                "../../assets/",
                $set,
                "/",
                $color,
                "N.svg"
            ))),
            bishop: image(include_bytes!(concat!(
                "../../assets/",
                $set,
                "/",
                $color,
                "B.svg"
            ))),
            rook: image(include_bytes!(concat!(
                "../../assets/",
                $set,
                "/",
                $color,
                "R.svg"
            ))),
            queen: image(include_bytes!(concat!(
                "../../assets/",
                $set,
                "/",
                $color,
                "Q.svg"
            ))),
            king: image(include_bytes!(concat!(
                "../../assets/",
                $set,
                "/",
                $color,
                "K.svg"
            ))),
        }
    };
}

macro_rules! set_images {
    ($set:literal) => {{
        static IMAGES: OnceLock<Images> = OnceLock::new();
        IMAGES.get_or_init(|| ByColor {
            white: side_images!($set, "w"),
            black: side_images!($set, "b"),
        })
    }};
}

fn images(set: PieceSet) -> &'static Images {
    match set {
        PieceSet::Cburnett => set_images!("cburnett"),
        PieceSet::Merida => set_images!("merida"),
        PieceSet::Chessnut => set_images!("chessnut"),
        PieceSet::Fantasy => set_images!("fantasy"),
        PieceSet::Spatial => set_images!("spatial"),
        PieceSet::Kosal => set_images!("kosal"),
        PieceSet::Governor => set_images!("governor"),
        PieceSet::Letter => set_images!("letter"),
    }
}

/// The letter for a piece.
pub fn piece_letter(piece: Piece) -> char {
    piece.char()
}

/// The cached GPUI image for a piece.
pub fn piece_image(set: PieceSet, piece: Piece) -> Arc<Image> {
    Arc::clone(images(set).piece(piece))
}
