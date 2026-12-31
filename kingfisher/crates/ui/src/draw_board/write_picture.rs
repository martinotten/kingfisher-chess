//! The board as an SVG document that needs no other file.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui::Rgba;
use shakmaty::{Board, Square};

use super::compute_geometry::{BoardGeometry, Orientation, is_light_square};
use super::describe_shapes::{Arrow, Circle};
use super::render_scene::{RING_WIDTH, SHAPE_ALPHA, shape_colour};
use super::{PieceSet, piece_image};
use crate::apply_theme::Palette;

/// Width and height of the picture in pixels.
const SIDE: f32 = 1024.0;

/// What a picture of a board shows.
pub struct BoardPicture<'a> {
    /// The pieces and their squares.
    pub board: &'a Board,
    /// The side at the bottom.
    pub orientation: Orientation,
    /// How the pieces look.
    pub pieces: PieceSet,
    /// The colours of the squares and shapes.
    pub palette: Palette,
    /// Marked squares.
    pub circles: Vec<Circle>,
    /// Drawn arrows.
    pub arrows: Vec<Arrow>,
}

impl BoardPicture<'_> {
    /// Writes the picture as an SVG document.
    pub fn to_svg(&self) -> String {
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SIDE}" height="{SIDE}" viewBox="0 0 {SIDE} {SIDE}">"#
        );
        let geometry = BoardGeometry::new(SIDE, self.orientation);
        for square in Square::ALL {
            svg.push_str(&self.square(geometry, square));
        }
        for circle in &self.circles {
            svg.push_str(&self.circle(geometry, circle));
        }
        for arrow in &self.arrows {
            svg.push_str(&self.arrow(geometry, arrow));
        }
        svg.push_str("</svg>\n");
        svg
    }

    fn square(&self, geometry: BoardGeometry, square: Square) -> String {
        let Some(rect) = geometry.square_rect(square) else {
            return String::new();
        };
        let fill = if is_light_square(square) {
            self.palette.board_light
        } else {
            self.palette.board_dark
        };
        let place = format!(
            r#"x="{}" y="{}" width="{}" height="{}""#,
            rect.x, rect.y, rect.width, rect.height
        );
        let mut drawn = format!(r#"<rect {place} fill="{}"/>"#, hex(fill));
        if let Some(piece) = self.board.piece_at(square) {
            // A picture of its own keeps the names inside one piece apart from those of the others.
            let image = piece_image(self.pieces, piece);
            let data = STANDARD.encode(image.bytes());
            let _written = write!(
                drawn,
                r#"<image {place} href="data:image/svg+xml;base64,{data}"/>"#
            );
        }
        drawn
    }

    fn circle(&self, geometry: BoardGeometry, circle: &Circle) -> String {
        let Some((x, y)) = geometry.square_center(circle.square) else {
            return String::new();
        };
        let cell = geometry.cell_size();
        let width = cell * RING_WIDTH;
        format!(
            r#"<circle cx="{x}" cy="{y}" r="{}" fill="none" stroke="{}" stroke-width="{width}" stroke-opacity="{SHAPE_ALPHA}"/>"#,
            cell / 2.0 - width * 1.5,
            hex(shape_colour(circle.color, self.palette)),
        )
    }

    fn arrow(&self, geometry: BoardGeometry, arrow: &Arrow) -> String {
        let outline = geometry.arrow_outline(arrow.from, arrow.to, arrow.width);
        let points: Vec<_> = outline
            .unwrap_or_default()
            .iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect();
        format!(
            r#"<polygon points="{}" fill="{}" fill-opacity="{}"/>"#,
            points.join(" "),
            hex(shape_colour(arrow.color, self.palette)),
            arrow.opacity,
        )
    }
}

fn hex(colour: Rgba) -> String {
    let part = |share: f32| (share * 255.0).round() as u8;
    let (red, green, blue) = (part(colour.r), part(colour.g), part(colour.b));
    format!("#{red:02x}{green:02x}{blue:02x}")
}

#[cfg(test)]
mod tests {
    use shakmaty::{Color, Role};

    use super::*;
    use crate::apply_theme::Theme;
    use crate::draw_board::ShapeColor;

    fn picture(board: &Board) -> BoardPicture<'_> {
        BoardPicture {
            board,
            orientation: Orientation::WhiteBottom,
            pieces: PieceSet::Cburnett,
            palette: Theme::default().palette,
            circles: Vec::new(),
            arrows: Vec::new(),
        }
    }

    fn encoded(pieces: PieceSet, color: Color, role: Role) -> String {
        STANDARD.encode(piece_image(pieces, role.of(color)).bytes())
    }

    #[test]
    fn the_start_position_has_every_square_and_piece() {
        let board = Board::new();
        let svg = picture(&board).to_svg();
        assert_eq!(svg.matches("<rect ").count(), 64);
        assert_eq!(svg.matches("<image ").count(), 32);
        assert!(!svg.contains("<circle") && !svg.contains("<polygon"));
        let palette = Theme::default().palette;
        for fill in [palette.board_light, palette.board_dark] {
            assert_eq!(svg.matches(&hex(fill)).count(), 32);
        }
    }

    #[test]
    fn pieces_stand_where_the_board_shows_them_from_either_side() {
        let mut board = Board::empty();
        board.set_piece_at(Square::A1, Role::King.of(Color::White));
        let king = encoded(PieceSet::Cburnett, Color::White, Role::King);
        let at = |x, y| {
            format!(
                r#"<image x="{x}" y="{y}" width="128" height="128" href="data:image/svg+xml;base64,{king}"/>"#
            )
        };
        let mut shown = picture(&board);
        assert!(shown.to_svg().contains(&at(0, 896)));
        shown.orientation = Orientation::BlackBottom;
        assert!(shown.to_svg().contains(&at(896, 0)));
        shown.pieces = PieceSet::Merida;
        assert!(!shown.to_svg().contains(&king));
        let merida = encoded(PieceSet::Merida, Color::White, Role::King);
        assert!(shown.to_svg().contains(&merida));
    }

    #[test]
    fn drawn_circles_and_arrows_are_part_of_the_picture() {
        let board = Board::empty();
        let mut shown = picture(&board);
        shown.circles = vec![Circle::new(Square::A8, ShapeColor::Red)];
        shown.arrows = vec![Arrow::new(Square::A1, Square::A8, ShapeColor::Green).opacity(0.5)];
        let svg = shown.to_svg();
        let palette = shown.palette;
        let circle = format!(
            r#"<circle cx="64" cy="64" r="48.64" fill="none" stroke="{}""#,
            hex(palette.shape_red)
        );
        assert!(svg.contains(&circle), "{svg}");
        assert!(svg.contains(r#" 64.0,64.0 "#), "{svg}");
        let arrow = format!(r#"fill="{}" fill-opacity="0.5""#, hex(palette.shape_green));
        assert!(svg.contains(&arrow), "{svg}");
    }

    #[test]
    fn colours_are_written_with_all_six_digits() {
        assert_eq!(hex(gpui::rgb(0x0a_00_ff)), "#0a00ff");
    }
}
