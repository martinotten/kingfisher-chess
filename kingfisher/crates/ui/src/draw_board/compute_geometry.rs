//! Pure board geometry: squares, points and arrow outlines without a window.

use serde::{Deserialize, Serialize};
use shakmaty::Square;

/// Which side of the board is at the bottom of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// White pieces at the bottom.
    WhiteBottom,
    /// Black pieces at the bottom.
    BlackBottom,
}

impl Orientation {
    /// Flips between the two orientations.
    pub fn flipped(self) -> Self {
        match self {
            Self::WhiteBottom => Self::BlackBottom,
            Self::BlackBottom => Self::WhiteBottom,
        }
    }
}

/// Where file and rank labels are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coordinates {
    /// No coordinates.
    Off,
    /// Labels inside the edge squares.
    #[default]
    Inside,
    /// Labels in a gutter around the board.
    Outside,
}

/// A rectangle in board-relative pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// Maps between squares and board-relative pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardGeometry {
    side: f32,
    padding: f32,
    orientation: Orientation,
}

impl BoardGeometry {
    /// Creates geometry for a square board area of `side` pixels.
    pub fn new(side: f32, orientation: Orientation) -> Self {
        Self {
            side,
            padding: 0.0,
            orientation,
        }
    }

    /// Fits a board with the given coordinate mode into a square of `side` pixels.
    ///
    /// Labels around the board shrink the squares, never the room next to the board.
    pub fn for_board(side: f32, orientation: Orientation, coordinates: Coordinates) -> Self {
        let padding = match coordinates {
            Coordinates::Outside => (side * 0.04).max(12.0),
            Coordinates::Inside | Coordinates::Off => 0.0,
        };
        Self::new(side - 2.0 * padding, orientation).with_padding(padding)
    }

    /// Adds a gutter of `padding` pixels around the board for outside coordinates.
    pub fn with_padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }

    /// The board square area size.
    pub fn side(&self) -> f32 {
        self.side
    }

    /// The gutter around the board.
    pub fn padding(&self) -> f32 {
        self.padding
    }

    /// The full outer size including the gutter.
    pub fn outer_side(&self) -> f32 {
        self.side + 2.0 * self.padding
    }

    /// The edge length of one square.
    pub fn cell_size(&self) -> f32 {
        self.side / 8.0
    }

    /// The orientation used by this geometry.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    fn valid_side(&self) -> bool {
        self.side.is_finite() && self.side > 0.0 && self.padding.is_finite()
    }

    fn column_row(&self, square: Square) -> (usize, usize) {
        let raw = usize::from(u8::from(square));
        let file = raw % 8;
        let rank = raw / 8;
        match self.orientation {
            Orientation::WhiteBottom => (file, 7 - rank),
            Orientation::BlackBottom => (7 - file, rank),
        }
    }

    /// The square at a screen column and row, counted from the top left.
    pub fn square_at(&self, column: usize, row: usize) -> Option<Square> {
        if column >= 8 || row >= 8 {
            return None;
        }
        let file = match self.orientation {
            Orientation::WhiteBottom => column,
            Orientation::BlackBottom => 7 - column,
        };
        let rank = match self.orientation {
            Orientation::WhiteBottom => 7 - row,
            Orientation::BlackBottom => row,
        };
        Square::try_from((rank * 8 + file) as u8).ok()
    }

    /// The rectangle of a square, or `None` when the board has no positive size.
    pub fn square_rect(&self, square: Square) -> Option<Rect> {
        if !self.valid_side() {
            return None;
        }
        let (column, row) = self.column_row(square);
        let cell = self.cell_size();
        Some(Rect {
            x: self.padding + column as f32 * cell,
            y: self.padding + row as f32 * cell,
            width: cell,
            height: cell,
        })
    }

    /// The centre of a square in board-relative pixels.
    pub fn square_center(&self, square: Square) -> Option<(f32, f32)> {
        let rect = self.square_rect(square)?;
        Some((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0))
    }

    /// The square containing a board-relative point, or `None` outside the board.
    pub fn point_to_square(&self, x: f32, y: f32) -> Option<Square> {
        if !self.valid_side() || !x.is_finite() || !y.is_finite() {
            return None;
        }
        let local_x = x - self.padding;
        let local_y = y - self.padding;
        if local_x < 0.0 || local_y < 0.0 || local_x >= self.side || local_y >= self.side {
            return None;
        }
        let cell = self.cell_size();
        let column = ((local_x / cell).floor() as usize).min(7);
        let row = ((local_y / cell).floor() as usize).min(7);
        self.square_at(column, row)
    }

    /// The outline of an arrow from one square centre to another.
    ///
    /// `width` is the shaft width in squares. The polygon has seven points in
    /// board-relative pixels and is `None` for the same square or invalid width.
    pub fn arrow_outline(&self, from: Square, to: Square, width: f32) -> Option<Vec<(f32, f32)>> {
        if !self.valid_side() || from == to || !width.is_finite() || width <= 0.0 {
            return None;
        }
        let (fx, fy) = self.square_center(from)?;
        let (tx, ty) = self.square_center(to)?;
        let (dx, dy) = (tx - fx, ty - fy);
        let length = dx.hypot(dy);
        let (ux, uy) = (dx / length, dy / length);
        let cell = self.cell_size();
        let shaft = width * cell / 2.0;
        let head_half = cell * (width / 2.0 + 0.16);
        let head_length = cell * 0.42;
        let head = (length - head_length).max(0.0);
        let at = |along: f32, across: f32| -> (f32, f32) {
            (fx + ux * along - uy * across, fy + uy * along + ux * across)
        };
        Some(vec![
            at(0.0, -shaft),
            at(head, -shaft),
            at(head, -head_half),
            at(length, 0.0),
            at(head, head_half),
            at(head, shaft),
            at(0.0, shaft),
        ])
    }
}

/// Whether a square is a light square, independent of orientation.
pub fn is_light_square(square: Square) -> bool {
    let raw = usize::from(u8::from(square));
    (raw % 8 + raw / 8) % 2 == 1
}
