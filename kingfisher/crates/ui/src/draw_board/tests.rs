use super::choose_pieces::PieceSet;
use super::slide_pieces::{SlideSpeed, find_slides};
use std::sync::Arc;

use gpui::{TestAppContext, prelude::*};
use shakmaty::{CastlingMode, Chess, Color, Piece, Role, Square};

use super::compute_geometry::{BoardGeometry, Coordinates, Orientation, is_light_square};
use super::describe_shapes::{Arrow, Circle, ShapeColor};
use super::load_pieces::{piece_image, piece_letter};
use super::render_board::{Board, GhostPiece, geometry_for};

fn square(name: &str) -> Square {
    let parsed: Result<Square, _> = name.parse();
    parsed.expect("valid square")
}

fn piece(color: Color, role: Role) -> Piece {
    Piece { color, role }
}

fn close(left: (f32, f32), right: (f32, f32)) -> bool {
    (left.0 - right.0).abs() < 0.001 && (left.1 - right.1).abs() < 0.001
}

#[test]
fn square_rects_follow_orientation() {
    let white = BoardGeometry::new(400.0, Orientation::WhiteBottom);
    let a1 = white.square_rect(square("a1")).expect("a1");
    assert_eq!((a1.x, a1.y, a1.width, a1.height), (0.0, 350.0, 50.0, 50.0));
    let a8 = white.square_rect(square("a8")).expect("a8");
    assert_eq!((a8.x, a8.y), (0.0, 0.0));
    let h1 = white.square_rect(square("h1")).expect("h1");
    assert_eq!((h1.x, h1.y), (350.0, 350.0));
    let black = BoardGeometry::new(400.0, Orientation::BlackBottom);
    let a1_black = black.square_rect(square("a1")).expect("a1");
    assert_eq!((a1_black.x, a1_black.y), (350.0, 0.0));
    let h8_black = black.square_rect(square("h8")).expect("h8");
    assert_eq!((h8_black.x, h8_black.y), (0.0, 350.0));
    assert_eq!(white.cell_size(), 50.0);
}

#[test]
fn square_rects_include_padding() {
    let white = BoardGeometry::new(400.0, Orientation::WhiteBottom);
    let padded = white.with_padding(20.0);
    assert_eq!(padded.padding(), 20.0);
    assert_eq!(padded.side(), 400.0);
    assert_eq!(padded.outer_side(), 440.0);
    assert_eq!(padded.orientation(), Orientation::WhiteBottom);
    let padded_a1 = padded.square_rect(square("a1")).expect("a1");
    assert_eq!((padded_a1.x, padded_a1.y), (20.0, 370.0));
}

#[test]
fn orientation_flips() {
    assert_eq!(Orientation::WhiteBottom.flipped(), Orientation::BlackBottom);
    assert_eq!(Orientation::BlackBottom.flipped(), Orientation::WhiteBottom);
}

#[test]
fn point_and_square_round_trip_for_every_square() {
    for orientation in [Orientation::WhiteBottom, Orientation::BlackBottom] {
        for padding in [0.0, 16.0] {
            let geometry = BoardGeometry::new(320.0, orientation).with_padding(padding);
            for square in Square::ALL {
                let rect = geometry.square_rect(square).expect("square rect");
                let x = rect.x + rect.width * 0.37;
                let y = rect.y + rect.height * 0.61;
                assert_eq!(geometry.point_to_square(x, y), Some(square));
                assert_eq!(
                    geometry.square_center(square),
                    Some((rect.x + 20.0, rect.y + 20.0))
                );
            }
        }
    }
}

#[test]
fn point_to_square_rejects_points_outside_the_board() {
    let geometry = BoardGeometry::new(400.0, Orientation::WhiteBottom).with_padding(20.0);
    assert_eq!(geometry.point_to_square(20.0, 20.0), Some(Square::A8));
    assert_eq!(geometry.point_to_square(20.0, 419.999), Some(Square::A1));
    assert_eq!(geometry.point_to_square(19.9, 100.0), None);
    assert_eq!(geometry.point_to_square(100.0, 19.9), None);
    assert_eq!(geometry.point_to_square(420.0, 100.0), None);
    assert_eq!(geometry.point_to_square(100.0, 420.0), None);
    assert_eq!(geometry.point_to_square(f32::NAN, 100.0), None);
}

#[test]
fn square_at_maps_screen_cells_and_rejects_out_of_range() {
    let white = BoardGeometry::new(400.0, Orientation::WhiteBottom);
    let black = BoardGeometry::new(400.0, Orientation::BlackBottom);
    assert_eq!(white.square_at(0, 7), Some(Square::A1));
    assert_eq!(white.square_at(7, 0), Some(Square::H8));
    assert_eq!(black.square_at(7, 0), Some(Square::A1));
    assert_eq!(black.square_at(0, 7), Some(Square::H8));
    assert_eq!(white.square_at(8, 0), None);
    assert_eq!(white.square_at(0, 8), None);
}

#[test]
fn invalid_geometry_has_no_squares() {
    for side in [0.0, -10.0, f32::NAN] {
        let geometry = BoardGeometry::new(side, Orientation::WhiteBottom);
        assert_eq!(geometry.square_rect(Square::A1), None);
        assert_eq!(geometry.point_to_square(1.0, 1.0), None);
        assert_eq!(geometry.arrow_outline(Square::A1, Square::A2, 0.14), None);
        assert_eq!(geometry.square_center(Square::A1), None);
    }
    let padded = BoardGeometry::new(400.0, Orientation::WhiteBottom).with_padding(f32::NAN);
    assert_eq!(padded.square_rect(Square::A1), None);
}

#[test]
fn arrow_outline_has_seven_points_for_a_vertical_arrow() {
    let geometry = BoardGeometry::new(400.0, Orientation::WhiteBottom);
    let outline = geometry
        .arrow_outline(square("e2"), square("e4"), 0.14)
        .expect("outline");
    assert_eq!(outline.len(), 7);
    let expected = [
        (221.5, 325.0),
        (221.5, 246.0),
        (213.5, 246.0),
        (225.0, 225.0),
        (236.5, 246.0),
        (228.5, 246.0),
        (228.5, 325.0),
    ];
    for (point, want) in outline.iter().zip(expected) {
        assert!(close(*point, want), "point {point:?} != {want:?}");
    }
}

#[test]
fn arrow_outline_uses_width_head_and_rejects_bad_input() {
    let geometry = BoardGeometry::new(400.0, Orientation::BlackBottom).with_padding(10.0);
    let outline = geometry
        .arrow_outline(square("a1"), square("b1"), 0.2)
        .expect("outline");
    assert_eq!(outline.len(), 7);
    let wide = geometry
        .arrow_outline(square("a1"), square("b1"), 0.4)
        .expect("wide");
    assert_ne!(outline, wide);
    assert_eq!(
        geometry.arrow_outline(square("a1"), square("a1"), 0.14),
        None
    );
    for width in [0.0, -1.0, f32::NAN] {
        assert_eq!(
            geometry.arrow_outline(square("a1"), square("b2"), width),
            None
        );
    }
}

#[test]
fn light_squares_alternate() {
    assert!(!is_light_square(square("a1")));
    assert!(is_light_square(square("h1")));
    assert!(is_light_square(square("a8")));
    assert!(!is_light_square(square("h8")));
    assert!(is_light_square(square("e4")));
}

#[test]
fn arrows_clamp_opacity_and_width() {
    let arrow = Arrow::new(square("e2"), square("e4"), ShapeColor::Engine);
    assert_eq!(arrow.opacity, 0.8);
    assert_eq!(arrow.width, 0.14);
    assert_eq!(arrow.opacity(2.0).opacity, 1.0);
    assert_eq!(arrow.opacity(-1.0).opacity, 0.0);
    assert_eq!(arrow.opacity(f32::NAN).opacity, 0.0);
    assert_eq!(arrow.width(0.9).width, 0.5);
    assert_eq!(arrow.width(0.01).width, 0.05);
    assert_eq!(arrow.width(f32::INFINITY).width, 0.14);
}

#[test]
fn ghosts_and_circles_hold_their_values() {
    let pawn = piece(Color::White, Role::Pawn);
    let ghost = GhostPiece::new(square("e2"), pawn);
    assert_eq!(ghost.offset(12.0, -4.0).offset_x, 12.0);
    assert_eq!(ghost.offset(12.0, -4.0).offset_y, -4.0);
    assert_eq!(ghost.offset(f32::NAN, 3.0).offset_x, 0.0);
    assert_eq!(ghost.offset(3.0, f32::NAN).offset_y, 0.0);
    let circle = Circle::new(square("e4"), ShapeColor::Red);
    assert_eq!(circle.square, Square::E4);
    assert_eq!(circle.color, ShapeColor::Red);
    assert_eq!(ShapeColor::Green, ShapeColor::Green);
    assert_ne!(ShapeColor::Green, ShapeColor::Yellow);
}

#[test]
fn every_set_has_an_own_image_for_every_piece() {
    let mut seen = std::collections::HashSet::new();
    for set in PieceSet::ALL {
        for color in [Color::White, Color::Black] {
            for role in Role::ALL {
                let piece = piece(color, role);
                let image = piece_image(set, piece);
                assert!(Arc::ptr_eq(&image, &piece_image(set, piece)));
                let text = std::str::from_utf8(&image.bytes).expect("SVG text");
                assert!(text.contains("<svg"), "{} {piece:?}", set.id());
                assert!(seen.insert(image.bytes.clone()), "{} {piece:?}", set.id());
            }
        }
        assert!(!set.name().is_empty());
    }
    assert_eq!(piece_letter(piece(Color::White, Role::Knight)), 'N');
    assert_eq!(piece_letter(piece(Color::Black, Role::Queen)), 'q');
}

#[test]
fn every_piece_file_shows_the_piece_it_is_named_after() {
    // The files of one role look alike for both colours; a mixed up file does not.
    let bytes = |color, role| {
        let image = piece_image(PieceSet::Cburnett, piece(color, role));
        image.bytes.clone()
    };
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/cburnett");
    for color in [Color::White, Color::Black] {
        for role in Role::ALL {
            let name = format!("{}{}.svg", color.char(), role.upper_char());
            let file = std::fs::read(folder.join(&name)).expect("piece file");
            assert_eq!(bytes(color, role), file, "{name}");
        }
    }
}

fn slides(before: &str, after: &str) -> Vec<(String, String)> {
    let board = |fen: &str| fen.parse::<shakmaty::Board>().expect("placement");
    let mut slides: Vec<_> = find_slides(&board(before), &board(after))
        .into_iter()
        .map(|slide| (slide.from.to_string(), slide.to.to_string()))
        .collect();
    slides.sort();
    slides
}

fn way(from: &str, to: &str) -> (String, String) {
    (from.to_owned(), to.to_owned())
}

#[test]
fn moved_pieces_are_found_forwards_and_backwards() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
    let e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR";
    assert_eq!(slides(start, start), []);
    assert_eq!(slides(start, e4), [way("e2", "e4")]);
    assert_eq!(slides(e4, start), [way("e4", "e2")]);
    // Castling moves two pieces, a capture one.
    assert_eq!(
        slides("4k3/8/8/8/8/8/8/4K2R", "4k3/8/8/8/8/8/8/5RK1"),
        [way("e1", "g1"), way("h1", "f1")]
    );
    assert_eq!(
        slides("4k3/8/8/3p4/4P3/8/8/4K3", "4k3/8/8/3P4/8/8/8/4K3"),
        [way("e4", "d5")]
    );
    // A new queen comes from nowhere.
    assert_eq!(slides("4k3/P7/8/8/8/8/8/4K3", "Q3k3/8/8/8/8/8/8/4K3"), []);
}

#[test]
fn of_two_equal_pieces_the_nearer_one_slides_and_another_position_jumps() {
    assert_eq!(
        slides("4k3/8/8/8/8/8/8/R3K2R", "4k3/8/8/8/8/8/8/1R2KR2"),
        [way("a1", "b1"), way("h1", "f1")]
    );
    assert_eq!(
        slides("4k3/8/8/8/8/8/PPPP4/4K3", "4k3/8/8/8/8/PPPP4/8/4K3").len(),
        4
    );
    assert_eq!(
        slides("4k3/8/8/8/8/8/PPPPP3/4K3", "4k3/8/8/8/8/PPPPP3/8/4K3"),
        []
    );
}

#[test]
fn slower_speeds_take_longer_and_off_takes_no_time() {
    let millis = [SlideSpeed::Fast, SlideSpeed::Normal, SlideSpeed::Slow]
        .map(|speed| speed.duration().expect("time"));
    assert!(millis.is_sorted() && millis[0] < millis[1] && millis[1] < millis[2]);
    assert_eq!(SlideSpeed::Off.duration(), None);
}

#[test]
fn cburnett_licence_notice_is_carried_over() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let notice = std::fs::read_to_string(manifest.join("assets/NOTICE-cburnett")).expect("notice");
    for needle in [
        "Colin M.L. Burnett",
        "GPL-2.0-or-later",
        "https://github.com/lichess-org/lila/tree/master/public/piece/cburnett",
    ] {
        assert!(notice.contains(needle), "notice missing {needle}");
    }
    for name in [
        "wK", "wQ", "wR", "wB", "wN", "wP", "bK", "bQ", "bR", "bB", "bN", "bP",
    ] {
        let path = manifest.join(format!("assets/cburnett/{name}.svg"));
        assert!(path.is_file(), "missing {}", path.display());
    }
}

#[test]
fn board_geometry_matches_board_configuration() {
    let white = geometry_for(480.0, Orientation::WhiteBottom, Coordinates::Off);
    assert_eq!(white.padding(), 0.0);
    let inside = geometry_for(480.0, Orientation::WhiteBottom, Coordinates::Inside);
    assert_eq!(inside.padding(), 0.0);
    let outside = geometry_for(480.0, Orientation::BlackBottom, Coordinates::Outside);
    assert!((outside.padding() - 19.2).abs() < 0.001);
    assert_eq!(outside.orientation(), Orientation::BlackBottom);
}

fn checked_position() -> Chess {
    let fen: shakmaty::fen::Fen = "4k3/8/8/8/8/8/4R3/4K3 b - - 0 1".parse().expect("fen");
    let setup = fen.into_setup();
    setup
        .position(CastlingMode::Standard)
        .expect("legal position")
}

struct BoardView {
    board: gpui::Entity<Board>,
}

impl gpui::Render for BoardView {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div().size_full().child(self.board.clone())
    }
}

fn install_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::apply_theme::apply_theme(cx, crate::apply_theme::ThemeSettings::default(), false);
        crate::translate_text::Language::English.apply(cx);
    });
}

#[gpui::test]
async fn board_renders_pieces_highlight_positions_and_shapes(cx: &mut TestAppContext) {
    install_theme(cx);
    let start = Chess::new();
    let board = Board::from_position("board", &start)
        .side(400.0)
        .last_move(square("e2"), square("e4"))
        .selected(Some(square("e2")))
        .destinations([square("e3"), square("e4")])
        .circles([Circle::new(square("d5"), ShapeColor::Green)])
        .arrows([
            Arrow::new(square("g1"), square("f3"), ShapeColor::Blue),
            Arrow::new(square("e2"), square("e4"), ShapeColor::Engine)
                .opacity(0.3)
                .width(0.25),
        ])
        .ghost(Some(GhostPiece::new(
            square("e2"),
            piece(Color::White, Role::Pawn),
        )));
    let (_view, visual) = cx.add_window_view(|_, cx| BoardView {
        board: cx.new(|_| board),
    });
    let piece = visual.debug_bounds("board-piece-e2").expect("e2 pawn");
    assert_eq!(f32::from(piece.size.width), 50.0);
    assert_eq!(f32::from(piece.size.height), 50.0);
    assert!(visual.debug_bounds("board-piece-a1").is_some());
    assert!(visual.debug_bounds("board-ghost").is_some());
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Chess board"), "{tree}");
}

#[gpui::test]
async fn board_draws_outside_labels_for_black_orientation(cx: &mut TestAppContext) {
    install_theme(cx);
    let board = Board::from_position("flipped", &Chess::new())
        .side(400.0)
        .orientation(Orientation::BlackBottom)
        .coordinates(Coordinates::Outside)
        .label("Study board");
    let (_view, visual) = cx.add_window_view(|_, cx| BoardView {
        board: cx.new(|_| board),
    });
    assert!(visual.debug_bounds("flipped-file-0").is_some());
    assert!(visual.debug_bounds("flipped-file-7").is_some());
    assert!(visual.debug_bounds("flipped-rank-0").is_some());
    assert!(visual.debug_bounds("flipped-rank-7").is_some());
    assert!(visual.debug_bounds("flipped-ghost").is_none());
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Study board"), "{tree}");
}

#[gpui::test]
async fn board_renders_check_inside_labels_and_german_label(cx: &mut TestAppContext) {
    install_theme(cx);
    cx.update(|cx| crate::translate_text::Language::German.apply(cx));
    let board = Board::from_position("checked", &checked_position())
        .side(240.0)
        .coordinates(Coordinates::Inside);
    let (_view, visual) = cx.add_window_view(|_, cx| BoardView {
        board: cx.new(|_| board),
    });
    assert!(visual.debug_bounds("checked-piece-e2").is_some());
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Schachbrett"), "{tree}");
}

#[gpui::test]
async fn inside_file_labels_keep_bottom_margin(cx: &mut TestAppContext) {
    install_theme(cx);
    for (id, side) in [("inside-small", 240.0_f32), ("inside-large", 514.0_f32)] {
        let board = Board::from_position(id, &Chess::new())
            .side(side)
            .coordinates(Coordinates::Inside);
        let (_view, visual) = cx.add_window_view(|_, cx| BoardView {
            board: cx.new(|_| board),
        });
        let board_bounds = visual.debug_bounds(id).expect("board bounds");
        let board_bottom = f32::from(board_bounds.origin.y + board_bounds.size.height);
        for column in 0..8 {
            let selector: &'static str = Box::leak(format!("{id}-file-{column}").into_boxed_str());
            let label = visual.debug_bounds(selector).expect("file label");
            let bottom = f32::from(label.origin.y + label.size.height);
            assert!(
                bottom <= board_bottom - 1.0,
                "{id} file {column}: bottom {bottom} vs board {board_bottom}"
            );
        }
    }
}

#[gpui::test]
async fn board_without_coordinates_or_pieces_renders_cleanly(cx: &mut TestAppContext) {
    install_theme(cx);
    let fen: shakmaty::fen::Fen = "4k3/8/8/8/8/8/8/4K3 w - - 0 1".parse().expect("fen");
    let empty = fen
        .into_setup()
        .position(CastlingMode::Standard)
        .expect("empty position");
    let board = Board::from_position("empty", &empty).side(160.0);
    let (_view, visual) = cx.add_window_view(|_, cx| BoardView {
        board: cx.new(|_| board),
    });
    assert!(visual.debug_bounds("empty-piece-a1").is_none());
    assert!(visual.debug_bounds("empty-file-0").is_none());
}

#[test]
fn piece_images_are_infallible_and_geometry_matches_board_settings() {
    for color in [Color::White, Color::Black] {
        for role in [
            Role::Pawn,
            Role::Knight,
            Role::Bishop,
            Role::Rook,
            Role::Queen,
            Role::King,
        ] {
            let image = piece_image(PieceSet::Cburnett, piece(color, role));
            assert!(!image.bytes.is_empty());
        }
    }
    let geometry = BoardGeometry::for_board(480.0, Orientation::WhiteBottom, Coordinates::Outside);
    assert!(geometry.padding() > 12.0);
    let board = Board::from_position("geometry", &Chess::new())
        .side(480.0)
        .orientation(Orientation::BlackBottom)
        .coordinates(Coordinates::Outside);
    let board_geometry = board.geometry();
    assert_eq!(board_geometry.orientation(), Orientation::BlackBottom);
    assert!(!board_geometry.padding().is_nan());
    assert_eq!(
        geometry_for(480.0, Orientation::BlackBottom, Coordinates::Outside),
        board_geometry
    );
}

#[gpui::test]
async fn board_draws_all_shape_colors_and_occupied_destinations(cx: &mut TestAppContext) {
    install_theme(cx);
    let board = Board::from_position("shapes", &Chess::new())
        .side(320.0)
        .destinations([square("e7"), square("e4")])
        .circles([
            Circle::new(square("a1"), ShapeColor::Red),
            Circle::new(square("b1"), ShapeColor::Yellow),
            Circle::new(square("c1"), ShapeColor::Blue),
            Circle::new(square("d1"), ShapeColor::Engine),
        ])
        .arrows([
            Arrow::new(square("g1"), square("f3"), ShapeColor::Red),
            Arrow::new(square("g1"), square("f3"), ShapeColor::Yellow),
        ]);
    let (_view, visual) = cx.add_window_view(|_, cx| BoardView {
        board: cx.new(|_| board),
    });
    assert!(visual.debug_bounds("shapes-piece-e2").is_some());
}

#[gpui::test]
async fn board_with_invalid_side_skips_every_paint_layer(cx: &mut TestAppContext) {
    install_theme(cx);
    let board = Board::from_position("zero", &Chess::new())
        .side(0.0)
        .last_move(square("e2"), square("e4"))
        .selected(Some(square("e2")))
        .destinations([square("e4")])
        .circles([Circle::new(square("e4"), ShapeColor::Green)])
        .arrows([Arrow::new(square("e2"), square("e4"), ShapeColor::Green)])
        .ghost(Some(GhostPiece::new(
            square("e2"),
            piece(Color::White, Role::Pawn),
        )));
    let (_view, visual) = cx.add_window_view(|_, cx| BoardView {
        board: cx.new(|_| board),
    });
    assert!(visual.debug_bounds("zero-piece-e2").is_none());
}
