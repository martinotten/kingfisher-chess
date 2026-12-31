//! Drawing a shakmaty position with pieces, highlights, coordinates and shapes.

mod compute_geometry;
mod load_pieces;
mod render_board;
mod render_labels;
mod render_scene;
mod store_display;

pub use compute_geometry::{BoardGeometry, Coordinates, Orientation, Rect, is_light_square};
pub use load_pieces::{piece_image, piece_letter};
pub use render_board::{Arrow, Board, Circle, GhostPiece, ShapeColor};
pub use store_display::{
    ARROWS_KEY, BoardDisplay, COORDINATES_KEY, LAST_MOVE_KEY, LEGAL_MOVES_KEY, apply_display,
    current_display, settings_section,
};

#[cfg(test)]
mod tests;
