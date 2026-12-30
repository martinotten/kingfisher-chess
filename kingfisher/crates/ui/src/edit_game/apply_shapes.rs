//! Reads and toggles the shapes stored in a node's comments.

use kingfisher_domain::edit_tree::{Shape, ShapeBrush};
use kingfisher_domain::game_tree::Node;
use kingfisher_domain::read_comment::read;
use shakmaty::Square;

use crate::draw_board::{Arrow, Circle, ShapeColor};

/// The shapes of a node as editable domain values.
pub(crate) fn node_shape_list(node: &Node) -> Vec<Shape> {
    let mut shapes = Vec::new();
    for text in node.comments() {
        let parts = read(text);
        shapes.extend(parts.circles.into_iter().map(|circle| Shape {
            from: circle.square,
            to: None,
            brush: circle.brush,
        }));
        shapes.extend(parts.arrows.into_iter().map(|arrow| Shape {
            from: arrow.from,
            to: Some(arrow.to),
            brush: arrow.brush,
        }));
    }
    shapes
}

/// Adds a shape, or removes it when the same shape and colour exists.
pub(crate) fn toggle_shape(shapes: &mut Vec<Shape>, shape: Shape) {
    if let Some(index) = shapes.iter().position(|item| {
        item.from == shape.from && item.to == shape.to && item.brush == shape.brush
    }) {
        shapes.remove(index);
    } else {
        shapes.push(shape);
    }
}

fn color_for_brush(brush: ShapeBrush) -> ShapeColor {
    match brush {
        ShapeBrush::Green => ShapeColor::Green,
        ShapeBrush::Red => ShapeColor::Red,
        ShapeBrush::Yellow => ShapeColor::Yellow,
        ShapeBrush::Blue => ShapeColor::Blue,
    }
}

/// Paintable circles and arrows for the board.
pub(crate) fn board_shapes(node: &Node) -> (Vec<Circle>, Vec<Arrow>) {
    let mut circles = Vec::new();
    let mut arrows = Vec::new();
    for shape in node_shape_list(node) {
        let color = color_for_brush(shape.brush);
        match shape.to {
            Some(to) if to != shape.from => {
                arrows.push(Arrow::new(shape.from, to, color));
            }
            _ => circles.push(Circle::new(shape.from, color)),
        }
    }
    (circles, arrows)
}

/// The brush for a drawn shape colour.
pub(crate) fn brush_for_color(color: ShapeColor) -> Option<ShapeBrush> {
    match color {
        ShapeColor::Green => Some(ShapeBrush::Green),
        ShapeColor::Red => Some(ShapeBrush::Red),
        ShapeColor::Yellow => Some(ShapeBrush::Yellow),
        ShapeColor::Blue => Some(ShapeBrush::Blue),
        ShapeColor::Engine => None,
    }
}

/// Builds the domain shape for a drawn circle or arrow.
pub(crate) fn drawn_shape(from: Square, to: Option<Square>, color: ShapeColor) -> Option<Shape> {
    Some(Shape {
        from,
        to,
        brush: brush_for_color(color)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kingfisher_domain::edit_tree::Edit;
    use kingfisher_domain::game_tree::{GameTree, StartPosition};

    #[test]
    fn every_shape_colour_maps_both_ways_and_engine_is_not_editable() {
        for (brush, color) in [
            (ShapeBrush::Green, ShapeColor::Green),
            (ShapeBrush::Red, ShapeColor::Red),
            (ShapeBrush::Yellow, ShapeColor::Yellow),
            (ShapeBrush::Blue, ShapeColor::Blue),
        ] {
            assert_eq!(color_for_brush(brush), color);
            assert_eq!(brush_for_color(color), Some(brush));
            let shape = drawn_shape(Square::E4, Some(Square::E5), color).expect("shape");
            assert_eq!(shape.brush, brush);
        }
        assert_eq!(brush_for_color(ShapeColor::Engine), None);
        assert_eq!(drawn_shape(Square::E4, None, ShapeColor::Engine), None);
    }

    #[test]
    fn toggle_shape_adds_and_removes_a_matching_shape() {
        let mut shapes = Vec::new();
        let shape = Shape {
            from: Square::A1,
            to: Some(Square::B2),
            brush: ShapeBrush::Red,
        };
        toggle_shape(&mut shapes, shape);
        assert_eq!(shapes, vec![shape]);
        toggle_shape(&mut shapes, shape);
        assert!(shapes.is_empty());
        for changed in [
            Shape {
                from: Square::A1,
                to: Some(Square::B3),
                brush: ShapeBrush::Red,
            },
            Shape {
                from: Square::A1,
                to: Some(Square::B2),
                brush: ShapeBrush::Blue,
            },
        ] {
            let mut single = vec![shape];
            toggle_shape(&mut single, changed);
            assert_eq!(single.len(), 2);
        }
        let node = GameTree::new(StartPosition::standard());
        let (circles, arrows) = board_shapes(node.node(node.root()).expect("root"));
        assert!(circles.is_empty() && arrows.is_empty());
        let mut game = kingfisher_app::edit_game::EditedGame::new();
        let selected = game.selected();
        game.apply(Edit::SetShapes {
            node: selected,
            shapes: vec![Shape {
                from: Square::A1,
                to: Some(Square::A1),
                brush: ShapeBrush::Green,
            }],
        })
        .expect("degenerate arrow is stored");
        let node = game.tree().node(selected).expect("selected node");
        let (circles, arrows) = board_shapes(node);
        assert_eq!(circles.len(), 1);
        assert!(arrows.is_empty());
    }
}
