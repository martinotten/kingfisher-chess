//! The complete state passed to an [`super::EnterMoveView`].

use shakmaty::Chess;

use crate::draw_board::{Arrow, Circle, Coordinates, Orientation};

/// Every visual and behavioural input of the board view in one value.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardState {
    /// The position to draw.
    pub position: Chess,
    /// Squares of the last move.
    pub last_move: Option<(shakmaty::Square, shakmaty::Square)>,
    /// Board orientation.
    pub orientation: Orientation,
    /// Board side length in pixels.
    pub side: f32,
    /// Coordinate label mode.
    pub coordinates: Coordinates,
    /// Whether premoves may be queued.
    pub premove_allowed: bool,
    /// User and engine circles.
    pub circles: Vec<Circle>,
    /// User and engine arrows.
    pub arrows: Vec<Arrow>,
    /// Read-only boards reject moves and drawings.
    pub read_only: bool,
}

impl BoardState {
    /// Creates the default state for a position.
    pub fn new(position: &Chess) -> Self {
        Self {
            position: position.clone(),
            last_move: None,
            orientation: Orientation::WhiteBottom,
            side: 480.0,
            coordinates: Coordinates::Off,
            premove_allowed: false,
            circles: Vec::new(),
            arrows: Vec::new(),
            read_only: false,
        }
    }
}
