//! The board element: squares, pieces, highlights and shapes.

use std::rc::Rc;

use gpui::{
    App, Context, Div, ElementId, ImageSource, IntoElement, Render, Role, SharedString, Stateful,
    Styled, Window, canvas, div, img, prelude::*, px,
};
use shakmaty::{Board as ChessBoard, Chess, Piece, Position, Square};

use super::compute_geometry::{BoardGeometry, Coordinates, Orientation};
use super::load_pieces::piece_image;
use super::render_labels::render_coordinates;
use super::render_scene::{Painter, Scene};
use crate::apply_theme::Theme;
use crate::translate_text::Language;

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

/// A translucent piece shown while dragging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhostPiece {
    /// The square the ghost sits on.
    pub square: Square,
    /// The dragged piece.
    pub piece: Piece,
    /// Horizontal pixel offset from the square origin.
    pub offset_x: f32,
    /// Vertical pixel offset from the square origin.
    pub offset_y: f32,
}
impl GhostPiece {
    /// Creates a ghost on a square.
    pub fn new(square: Square, piece: Piece) -> Self {
        Self {
            square,
            piece,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
    /// Moves the ghost by a pixel offset.
    pub fn offset(mut self, x: f32, y: f32) -> Self {
        if x.is_finite() {
            self.offset_x = x;
        }
        if y.is_finite() {
            self.offset_y = y;
        }
        self
    }
}
pub(crate) fn geometry_for(
    side: f32,
    orientation: Orientation,
    coordinates: Coordinates,
) -> BoardGeometry {
    BoardGeometry::for_board(side, orientation, coordinates)
}
/// A board element drawing a shakmaty position with highlights and shapes.
pub struct Board {
    id: SharedString,
    board: ChessBoard,
    check: Option<Square>,
    orientation: Orientation,
    coordinates: Coordinates,
    last_move: Option<(Square, Square)>,
    selected: Option<Square>,
    drop_target: Option<Square>,
    cursor: Option<Square>,
    dimmed: Option<Square>,
    destinations: Rc<[Square]>,
    circles: Rc<[Circle]>,
    arrows: Rc<[Arrow]>,
    ghost: Option<GhostPiece>,
    side: f32,
    label: Option<SharedString>,
}
impl Board {
    /// Creates a board for a position with the default size and white at the bottom.
    pub fn from_position(id: impl Into<SharedString>, position: &Chess) -> Self {
        let mut board = Self::from_board(id, position.board());
        board.check = position
            .is_check()
            .then(|| position.board().king_of(position.turn()))
            .flatten();
        board
    }

    /// Creates a board from a raw piece placement, which may be illegal.
    pub fn from_board(id: impl Into<SharedString>, position: &ChessBoard) -> Self {
        Self {
            id: id.into(),
            board: position.clone(),
            check: None,
            orientation: Orientation::WhiteBottom,
            coordinates: Coordinates::Off,
            last_move: None,
            selected: None,
            drop_target: None,
            cursor: None,
            dimmed: None,
            destinations: Rc::from([]),
            circles: Rc::from([]),
            arrows: Rc::from([]),
            ghost: None,
            side: 480.0,
            label: None,
        }
    }

    /// Sets the board side length in pixels.
    pub fn side(mut self, side: f32) -> Self {
        self.side = side;
        self
    }

    /// Sets the orientation.
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Sets the coordinate label mode.
    pub fn coordinates(mut self, coordinates: Coordinates) -> Self {
        self.coordinates = coordinates;
        self
    }

    /// Highlights the from and to squares of the last move.
    pub fn last_move(mut self, from: Square, to: Square) -> Self {
        self.last_move = Some((from, to));
        self
    }

    /// Highlights a selected square.
    pub fn selected(mut self, square: Option<Square>) -> Self {
        self.selected = square;
        self
    }

    /// Highlights the square a dragged piece is currently over.
    pub fn drop_target(mut self, square: Option<Square>) -> Self {
        self.drop_target = square;
        self
    }

    /// Shows the keyboard cursor outline on a square.
    pub fn cursor(mut self, square: Option<Square>) -> Self {
        self.cursor = square;
        self
    }

    /// Dims the piece on the given square while it is being dragged.
    pub fn dimmed(mut self, square: Option<Square>) -> Self {
        self.dimmed = square;
        self
    }

    /// Shows legal destination markers.
    pub fn destinations(mut self, squares: impl IntoIterator<Item = Square>) -> Self {
        self.destinations = squares.into_iter().collect::<Vec<_>>().into();
        self
    }

    /// Draws circles.
    pub fn circles(mut self, circles: impl IntoIterator<Item = Circle>) -> Self {
        self.circles = circles.into_iter().collect::<Vec<_>>().into();
        self
    }

    /// Draws arrows.
    pub fn arrows(mut self, arrows: impl IntoIterator<Item = Arrow>) -> Self {
        self.arrows = arrows.into_iter().collect::<Vec<_>>().into();
        self
    }

    /// Shows a ghost piece while dragging.
    pub fn ghost(mut self, ghost: Option<GhostPiece>) -> Self {
        self.ghost = ghost;
        self
    }

    /// Overrides the accessible label.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The geometry used to hit-test this board.
    pub fn geometry(&self) -> BoardGeometry {
        geometry_for(self.side, self.orientation, self.coordinates)
    }

    fn scene(&self) -> Scene {
        Scene {
            board: self.board.clone(),
            check: self.check,
            last_move: self.last_move,
            selected: self.selected,
            drop_target: self.drop_target,
            cursor: self.cursor,
            destinations: Rc::clone(&self.destinations),
            circles: Rc::clone(&self.circles),
            arrows: Rc::clone(&self.arrows),
        }
    }

    fn render_pieces(&self, geometry: BoardGeometry) -> Vec<gpui::AnyElement> {
        let mut pieces = Vec::new();
        for square in Square::ALL {
            let Some(piece) = self.board.piece_at(square) else {
                continue;
            };
            let Some(rect) = geometry.square_rect(square) else {
                continue;
            };
            let image = piece_image(piece);
            let debug = format!("{}-piece-{}", self.id, square_name(square));
            let dimmed = self.dimmed == Some(square);
            let element = img(ImageSource::Image(image))
                .id(ElementId::from(format!("{}-piece-{square}", self.id)))
                .debug_selector(move || debug)
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .size(px(rect.width))
                .when(dimmed, |element| element.opacity(0.35));
            pieces.push(element.into_any_element());
        }
        pieces
    }

    fn render_ghost(&self, geometry: BoardGeometry) -> Option<gpui::AnyElement> {
        let ghost = self.ghost?;
        let rect = geometry.square_rect(ghost.square)?;
        let image = piece_image(ghost.piece);
        let debug = format!("{}-ghost", self.id);
        Some(
            img(ImageSource::Image(image))
                .id(ElementId::from(format!("{}-ghost", self.id)))
                .debug_selector(move || debug)
                .absolute()
                .left(px(rect.x + ghost.offset_x))
                .top(px(rect.y + ghost.offset_y))
                .size(px(rect.width))
                .opacity(0.75)
                .into_any_element(),
        )
    }
}

fn square_name(square: Square) -> String {
    let raw = u8::from(square);
    let file = (b'a' + raw % 8) as char;
    let rank = raw / 8 + 1;
    format!("{file}{rank}")
}
fn board_canvas(
    geometry: BoardGeometry,
    theme: Theme,
    scene: Scene,
    shapes: bool,
) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let painter = Painter {
                scene: &scene,
                theme,
                geometry,
                origin: bounds.origin,
            };
            if shapes {
                painter.paint_shapes(window);
            } else {
                painter.paint_background(window);
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl Board {
    /// Builds the board element for use inside another view.
    pub fn build_element(&self, cx: &App) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let geometry = geometry_for(self.side, self.orientation, self.coordinates);
        let outer = geometry.outer_side();
        let label = self.label.clone().unwrap_or_else(|| {
            SharedString::from(crate::translate_text::tr!(language, "board.label"))
        });
        let debug_id = self.id.to_string();
        let background_scene = self.scene();
        let shape_scene = background_scene.clone();
        let background_canvas = board_canvas(geometry, theme, background_scene, false);
        let shape_canvas = board_canvas(geometry, theme, shape_scene, true);
        let labels = render_coordinates(&self.id, geometry, self.coordinates, &theme);
        let pieces = self.render_pieces(geometry);
        let ghost = self.render_ghost(geometry);
        div()
            .id(self.id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Group)
            .aria_label(label)
            .relative()
            .size(px(outer))
            .child(background_canvas)
            .children(pieces)
            .child(shape_canvas)
            .children(ghost)
            .children(labels)
    }
}

impl Render for Board {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.build_element(cx)
    }
}
