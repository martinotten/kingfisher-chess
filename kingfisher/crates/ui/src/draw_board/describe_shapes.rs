//! Circles and arrows drawn on a board.

use shakmaty::Square;

/// A colour kind for circles and arrows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeColor {
    /// Green.
    Green,
    /// Red.
    Red,
    /// Yellow.
    Yellow,
    /// Blue.
    Blue,
    /// Engine arrow colour.
    Engine,
}

/// A drawn circle on one square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    /// The square carrying the circle.
    pub square: Square,
    /// The colour kind.
    pub color: ShapeColor,
}

impl Circle {
    /// Creates a circle on a square.
    pub fn new(square: Square, color: ShapeColor) -> Self {
        Self { square, color }
    }
}

/// A drawn arrow between two squares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrow {
    /// Start square.
    pub from: Square,
    /// End square.
    pub to: Square,
    /// Colour kind.
    pub color: ShapeColor,
    /// Opacity from 0 to 1.
    pub opacity: f32,
    /// Shaft width in squares.
    pub width: f32,
}

impl Arrow {
    /// Creates an arrow with the default width and opacity.
    pub fn new(from: Square, to: Square, color: ShapeColor) -> Self {
        Self {
            from,
            to,
            color,
            opacity: 0.8,
            width: 0.14,
        }
    }

    /// Sets the opacity, clamped to 0..=1.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    /// Sets the shaft width in squares, clamped to 0.05..=0.5.
    pub fn width(mut self, width: f32) -> Self {
        self.width = if width.is_finite() {
            width.clamp(0.05, 0.5)
        } else {
            0.14
        };
        self
    }
}
