//! Drawing a shakmaty position with pieces, highlights, coordinates and shapes.

mod choose_pieces;
mod compute_geometry;
mod describe_shapes;
mod draw_pieces;
mod load_pieces;
mod render_board;
mod render_labels;
mod render_scene;
mod slide_pieces;
mod store_display;
mod write_picture;

pub use choose_pieces::PieceSet;
pub use compute_geometry::{BoardGeometry, Coordinates, Orientation, Rect, is_light_square};
pub use describe_shapes::{Arrow, Circle, ShapeColor};
pub use draw_pieces::piece_picture;
pub use load_pieces::{piece_image, piece_letter};
pub use render_board::{Board, GhostPiece};
pub use slide_pieces::{Slide, SlideSpeed, Slides, find_slides};
pub use store_display::{
    ARROWS_KEY, BoardChange, BoardDisplay, COORDINATES_KEY, EVALUATION_KEY, LAST_MOVE_KEY,
    LEGAL_MOVES_KEY, PIECES_KEY, SLIDE_KEY,
};
pub use write_picture::BoardPicture;

#[cfg(test)]
mod tests;
