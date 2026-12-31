//! Painting the board background, highlights, shapes and arrows on canvases.

use std::rc::Rc;

use gpui::{Bounds, Corners, PathBuilder, Pixels, Point, Window, fill, point, px, size};
use shakmaty::{Board, Piece, Square};

use super::compute_geometry::{BoardGeometry, Rect, is_light_square};
use super::describe_shapes::{Arrow, Circle, ShapeColor};
use crate::apply_theme::{Palette, Theme};

/// Opacity of circles.
pub(super) const SHAPE_ALPHA: f32 = 0.78;
/// Width of a circle's ring and its distance from the edge, in squares.
pub(super) const RING_WIDTH: f32 = 0.08;

#[derive(Clone)]
pub(crate) struct Scene {
    pub(crate) board: Board,
    pub(crate) check: Option<Square>,
    pub(crate) last_move: Option<(Square, Square)>,
    pub(crate) selected: Option<Square>,
    pub(crate) drop_target: Option<Square>,
    pub(crate) cursor: Option<Square>,
    pub(crate) destinations: Rc<[Square]>,
    pub(crate) circles: Rc<[Circle]>,
    pub(crate) arrows: Rc<[Arrow]>,
}

pub(crate) struct Painter<'a> {
    pub(crate) scene: &'a Scene,
    pub(crate) theme: Theme,
    pub(crate) geometry: BoardGeometry,
    pub(crate) origin: Point<Pixels>,
}

fn bounds_of(rect: Rect, origin: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(origin.x + px(rect.x), origin.y + px(rect.y)),
        size(px(rect.width), px(rect.height)),
    )
}

pub(super) fn shape_colour(color: ShapeColor, palette: Palette) -> gpui::Rgba {
    match color {
        ShapeColor::Green => palette.shape_green,
        ShapeColor::Red => palette.shape_red,
        ShapeColor::Yellow => palette.shape_yellow,
        ShapeColor::Blue => palette.shape_blue,
        ShapeColor::Engine => palette.shape_engine,
    }
}

fn paint_square(painter: &Painter<'_>, square: Square, window: &mut Window) {
    let Some(rect) = painter.geometry.square_rect(square) else {
        return;
    };
    let palette = painter.theme.palette;
    let base = if is_light_square(square) {
        palette.board_light
    } else {
        palette.board_dark
    };
    let bounds = bounds_of(rect, painter.origin);
    window.paint_quad(fill(bounds, base));
    let last = painter
        .scene
        .last_move
        .is_some_and(|(from, to)| from == square || to == square);
    if last {
        window.paint_quad(fill(bounds, palette.board_last_move));
    }
    if painter.scene.check == Some(square) {
        window.paint_quad(fill(bounds, palette.board_check));
    }
    if painter.scene.selected == Some(square) {
        window.paint_quad(fill(bounds, palette.board_selected));
    }
}

fn inset_ring(rect: Rect, factor: f32) -> Rect {
    let inset = rect.width * factor;
    Rect {
        x: rect.x + inset,
        y: rect.y + inset,
        width: rect.width - 2.0 * inset,
        height: rect.height - 2.0 * inset,
    }
}

fn paint_destination(painter: &Painter<'_>, square: Square, window: &mut Window) {
    let Some(rect) = painter.geometry.square_rect(square) else {
        return;
    };
    let palette = painter.theme.palette;
    let occupied: Option<Piece> = painter.scene.board.piece_at(square);
    if occupied.is_some() {
        let ring = inset_ring(rect, 0.06);
        paint_ring(
            bounds_of(ring, painter.origin),
            palette.board_destination,
            rect.width * 0.07,
            window,
        );
    } else {
        let radius = rect.width * 0.15;
        let dot = Rect {
            x: rect.x + rect.width / 2.0 - radius,
            y: rect.y + rect.height / 2.0 - radius,
            width: radius * 2.0,
            height: radius * 2.0,
        };
        window.paint_quad(
            fill(bounds_of(dot, painter.origin), palette.board_destination)
                .corner_radii(Corners::all(px(radius))),
        );
    }
}

fn paint_ring(bounds: Bounds<Pixels>, color: gpui::Rgba, width: f32, window: &mut Window) {
    let radius = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) / 2.0;
    let mut quad = fill(bounds, color.opacity(0.0));
    quad.border_widths = px(width).into();
    quad.border_color = color.into();
    quad.corner_radii = Corners::all(px(radius));
    window.paint_quad(quad);
}

fn paint_circle(painter: &Painter<'_>, circle: &Circle, window: &mut Window) {
    let Some(rect) = painter.geometry.square_rect(circle.square) else {
        return;
    };
    let ring = inset_ring(rect, RING_WIDTH);
    let colour = shape_colour(circle.color, painter.theme.palette).opacity(SHAPE_ALPHA);
    paint_ring(
        bounds_of(ring, painter.origin),
        colour,
        rect.width * RING_WIDTH,
        window,
    );
}

fn paint_arrow(painter: &Painter<'_>, arrow: &Arrow, window: &mut Window) {
    let Some(outline) = painter
        .geometry
        .arrow_outline(arrow.from, arrow.to, arrow.width)
    else {
        return;
    };
    let points: Vec<Point<Pixels>> = outline
        .iter()
        .map(|(x, y)| point(painter.origin.x + px(*x), painter.origin.y + px(*y)))
        .collect();
    let mut path = PathBuilder::fill();
    path.add_polygon(&points, true);
    if let Ok(path) = path.build() {
        let colour = shape_colour(arrow.color, painter.theme.palette).opacity(arrow.opacity);
        window.paint_path(path, colour);
    }
}

fn paint_drop_target(painter: &Painter<'_>, square: Square, window: &mut Window) {
    if let Some(rect) = painter.geometry.square_rect(square) {
        let bounds = bounds_of(rect, painter.origin);
        window.paint_quad(fill(bounds, painter.theme.palette.board_selected));
        paint_ring(
            bounds_of(inset_ring(rect, 0.05), painter.origin),
            painter.theme.palette.focus_ring,
            rect.width * 0.06,
            window,
        );
    }
}

fn paint_cursor(painter: &Painter<'_>, square: Square, window: &mut Window) {
    if let Some(rect) = painter.geometry.square_rect(square) {
        paint_ring(
            bounds_of(inset_ring(rect, 0.06), painter.origin),
            painter.theme.palette.focus_ring,
            rect.width * 0.08,
            window,
        );
    }
}

impl Painter<'_> {
    pub(crate) fn paint_background(&self, window: &mut Window) {
        for square in Square::ALL {
            paint_square(self, square, window);
        }
        for &square in self.scene.destinations.iter() {
            paint_destination(self, square, window);
        }
        if let Some(square) = self.scene.drop_target {
            paint_drop_target(self, square, window);
        }
        if let Some(square) = self.scene.cursor {
            paint_cursor(self, square, window);
        }
    }

    pub(crate) fn paint_shapes(&self, window: &mut Window) {
        for circle in self.scene.circles.iter() {
            paint_circle(self, circle, window);
        }
        for arrow in self.scene.arrows.iter() {
            paint_arrow(self, arrow, window);
        }
    }
}
