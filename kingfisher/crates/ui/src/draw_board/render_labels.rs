//! Coordinate labels for the board.

use gpui::{AnyElement, ElementId, IntoElement, SharedString, div, prelude::*, px};
use shakmaty::Square;

use super::compute_geometry::{BoardGeometry, Coordinates, is_light_square};
use crate::apply_theme::Theme;

fn label(text: String, at: (f32, f32), font_size: f32, colour: gpui::Rgba) -> AnyElement {
    div()
        .absolute()
        .left(px(at.0))
        .top(px(at.1))
        .text_size(px(font_size))
        .text_color(colour)
        .child(text)
        .into_any_element()
}

fn square_at_column_row(geometry: &BoardGeometry, column: usize, row: usize) -> Option<Square> {
    geometry.square_at(column, row)
}

fn inside_color(square: Square, theme: &Theme) -> gpui::Rgba {
    if is_light_square(square) {
        theme.palette.board_coordinate_on_light
    } else {
        theme.palette.board_coordinate_on_dark
    }
}

fn inside_label(
    geometry: &BoardGeometry,
    theme: &Theme,
    position: (usize, usize),
    file: bool,
) -> Option<AnyElement> {
    let (column, row) = position;
    let square = square_at_column_row(geometry, column, row)?;
    let rect = geometry.square_rect(square)?;
    let font = theme.text.xs.min(rect.width * 0.24);
    let (text, x, y) = if file {
        let name = (b'a' + u8::from(square) % 8) as char;
        (
            name.to_string(),
            rect.x + rect.width - font * 0.8,
            rect.y + rect.height - font * 1.25,
        )
    } else {
        let rank = u8::from(square) / 8 + 1;
        (rank.to_string(), rect.x + font * 0.25, rect.y + font * 0.1)
    };
    Some(label(text, (x, y), font, inside_color(square, theme)))
}

fn outside_labels(geometry: &BoardGeometry, theme: &Theme, id: &SharedString) -> Vec<AnyElement> {
    let cell = geometry.cell_size();
    let padding = geometry.padding();
    let font = theme.text.xs.min(padding * 0.7);
    let mut labels = Vec::with_capacity(16);
    for column in 0..8 {
        let Some(square) = geometry.square_at(column, 7) else {
            continue;
        };
        let name = (b'a' + u8::from(square) % 8) as char;
        let x = padding + column as f32 * cell + (cell - font * 0.6) / 2.0;
        let y = padding + geometry.side() + (padding - font) * 0.35;
        let debug = format!("{id}-file-{column}");
        labels.push(
            div()
                .id(ElementId::from(format!("{id}-file-{column}")))
                .debug_selector(move || debug)
                .absolute()
                .left(px(x))
                .top(px(y))
                .text_size(px(font))
                .text_color(theme.palette.text)
                .child(name.to_string())
                .into_any_element(),
        );
    }
    for row in 0..8 {
        let Some(square) = geometry.square_at(0, row) else {
            continue;
        };
        let rank = u8::from(square) / 8 + 1;
        let x = (padding - font * 0.6) * 0.4;
        let y = padding + row as f32 * cell + (cell - font) / 2.0;
        let debug = format!("{id}-rank-{row}");
        labels.push(
            div()
                .id(ElementId::from(format!("{id}-rank-{row}")))
                .debug_selector(move || debug)
                .absolute()
                .left(px(x))
                .top(px(y))
                .text_size(px(font))
                .text_color(theme.palette.text)
                .child(rank.to_string())
                .into_any_element(),
        );
    }
    labels
}

/// Builds the coordinate label elements for the given mode.
pub(crate) fn render_coordinates(
    id: &SharedString,
    geometry: BoardGeometry,
    coordinates: Coordinates,
    theme: &Theme,
) -> Vec<AnyElement> {
    match coordinates {
        Coordinates::Off => Vec::new(),
        Coordinates::Outside => outside_labels(&geometry, theme, id),
        Coordinates::Inside => {
            let mut labels = Vec::with_capacity(16);
            for column in 0..8 {
                labels.extend(inside_label(&geometry, theme, (column, 7), true));
                labels.extend(inside_label(&geometry, theme, (0, column), false));
            }
            labels
        }
    }
}
