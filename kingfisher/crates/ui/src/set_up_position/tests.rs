#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "view tests drive whole editing journeys through real pointer and key events"
)]

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Bounds, Entity, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext, point, px,
    size,
};
use kingfisher_app::set_up_position::{
    FenError, SetupEffects, SetupIssue, SetupPositionFlow, SetupSnapshot,
};
use kingfisher_domain::set_up_position::{FenProblem, PositionProblem};
use shakmaty::{Color, Piece, Role, Square};

use super::SetupPositionView;
use super::compute_layout::SetupLayout;
use super::connect_setup::{SetupAccess, SetupEvent, SetupUpdate};
use super::translate_setup::{fen_error_text, issue_text};
use crate::apply_theme::{ThemeMode, ThemeSettings, apply_theme};
use crate::draw_board::{BoardGeometry, Orientation};
use crate::translate_text::Language;

struct Fixture {
    view: Entity<SetupPositionView>,
    flow: Rc<RefCell<SetupPositionFlow>>,
    events: Rc<RefCell<Vec<SetupEvent>>>,
}

#[derive(Clone, Copy)]
struct OpenOptions {
    dark: bool,
    width: f32,
    height: f32,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            dark: false,
            width: 1280.0,
            height: 800.0,
        }
    }
}

fn install(cx: &mut TestAppContext, dark: bool) {
    cx.update(|cx| {
        apply_theme(
            cx,
            ThemeSettings {
                mode: if dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                ..ThemeSettings::default()
            },
            false,
        );
        Language::English.apply(cx);
    });
}

fn access(flow: Rc<RefCell<SetupPositionFlow>>) -> SetupAccess {
    let reader = Rc::clone(&flow);
    SetupAccess::new(
        move |_| Some(reader.borrow().snapshot()),
        move |_, action| {
            let mut guard = flow.borrow_mut();
            let effects: SetupEffects = guard.apply(action.clone());
            let snapshot: SetupSnapshot = guard.snapshot();
            Some(SetupUpdate { snapshot, effects })
        },
    )
}

fn open(
    cx: &mut TestAppContext,
    flow: SetupPositionFlow,
    options: OpenOptions,
) -> (Fixture, &mut VisualTestContext) {
    let OpenOptions {
        dark,
        width,
        height,
    } = options;
    install(cx, dark);
    let flow = Rc::new(RefCell::new(flow));
    let events = Rc::new(RefCell::new(Vec::new()));
    let events_handle = Rc::clone(&events);
    let view_access = access(Rc::clone(&flow));
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = SetupPositionView::new(view_access, cx);
        view.set_event_handler(move |event, _| events_handle.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_resize(size(px(width), px(height)));
    for _ in 0..4 {
        draw(visual);
    }
    (Fixture { view, flow, events }, visual)
}

fn leak(id: &str) -> &'static str {
    Box::leak(id.to_owned().into_boxed_str())
}

fn draw(visual: &mut VisualTestContext) {
    for _ in 0..2 {
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.refresh();
        });
        visual.run_until_parked();
    }
}

fn bounds(visual: &mut VisualTestContext, id: &str) -> Bounds<Pixels> {
    visual
        .debug_bounds(leak(id))
        .unwrap_or_else(|| panic!("missing bounds for {id}"))
}

fn click(visual: &mut VisualTestContext, id: &str) {
    let target = bounds(visual, id);
    visual.simulate_click(target.center(), Modifiers::none());
    draw(visual);
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn assert_contains(tree: &str, expected: &[&str]) {
    for text in expected {
        assert!(tree.contains(text), "missing {text} in {tree}");
    }
}

fn aria_selected(visual: &mut VisualTestContext, id: &str) -> Option<bool> {
    let tree = a11y(visual);
    let value: serde_json::Value = serde_json::from_str(&tree).ok()?;
    let nodes = value.get("nodes")?.as_object()?;
    for node in nodes.values() {
        let element = node
            .get("element_id")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        if element.contains(&format!("\"{id}\"")) {
            return node.get("aria")?.get("selected")?.as_bool();
        }
    }
    None
}

fn square_center(
    visual: &mut VisualTestContext,
    orientation: Orientation,
    square: Square,
) -> gpui::Point<Pixels> {
    let board = bounds(visual, "setup-board-hit");
    let geometry = BoardGeometry::new(f32::from(board.size.width), orientation);
    let (x, y) = geometry.square_center(square).expect("square center");
    point(board.origin.x + px(x), board.origin.y + px(y))
}

fn click_square(visual: &mut VisualTestContext, orientation: Orientation, square: Square) {
    let target = square_center(visual, orientation, square);
    visual.simulate_click(target, Modifiers::none());
    draw(visual);
}

fn drag(visual: &mut VisualTestContext, start: gpui::Point<Pixels>, end: gpui::Point<Pixels>) {
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    draw(visual);
    visual.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    draw(visual);
    visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    draw(visual);
}

fn drag_board_square(
    visual: &mut VisualTestContext,
    orientation: Orientation,
    from: Square,
    to: Square,
) {
    let start = square_center(visual, orientation, from);
    let end = square_center(visual, orientation, to);
    drag(visual, start, end);
}

fn type_into(visual: &mut VisualTestContext, wrapper_id: &str, text: &str) {
    let wrapper = bounds(visual, wrapper_id);
    let target = point(
        wrapper.origin.x + wrapper.size.width / 2.0,
        wrapper.origin.y + px(36.0),
    );
    visual.simulate_click(target, Modifiers::none());
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_keystrokes("backspace");
    if !text.is_empty() {
        visual.simulate_input(text);
    }
    draw(visual);
}

fn focus_board(view: &Entity<SetupPositionView>, visual: &mut VisualTestContext) {
    let handle = view.read_with(visual, |view, _| view.board_focus.clone());
    visual.update(|window, cx| window.focus(&handle, cx));
    draw(visual);
}

fn is_focused(handle: &gpui::FocusHandle, visual: &mut VisualTestContext) -> bool {
    visual.update(|window, cx| handle.contains_focused(window, cx))
}

#[gpui::test]
async fn new_game_renders_controls_and_applies_without_question(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    for id in [
        "setup-position",
        "setup-board",
        "setup-board-hit",
        "setup-palette",
        "setup-piece-K",
        "setup-piece-Q",
        "setup-piece-R",
        "setup-piece-B",
        "setup-piece-N",
        "setup-piece-P",
        "setup-piece-k",
        "setup-piece-q",
        "setup-piece-r",
        "setup-piece-b",
        "setup-piece-n",
        "setup-piece-p",
        "setup-erase",
        "setup-side-w",
        "setup-side-b",
        "setup-castle-K",
        "setup-castle-Q",
        "setup-castle-k",
        "setup-castle-q",
        "setup-en-passant-select",
        "setup-halfmove-wrap",
        "setup-fullmove-wrap",
        "setup-fen-wrap",
        "setup-opening-wrap",
        "setup-start",
        "setup-clear",
        "setup-flip",
        "setup-apply",
        "setup-cancel",
        "setup-status",
    ] {
        assert!(visual.debug_bounds(leak(id)).is_some(), "missing {id}");
    }
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Set up position",
            "Pieces",
            "Side to move",
            "Castling rights",
            "En passant",
            "Halfmove clock",
            "Fullmove number",
            "FEN",
            "Opening",
            "Start position",
            "Clear",
            "Flip",
            "Apply position",
            "Cancel",
            "Valid position",
        ],
    );
    assert!(visual.debug_bounds("setup-confirm").is_none());
    click(visual, "setup-apply");
    let events = fixture.events.borrow();
    assert_eq!(events.len(), 1);
    match &events[0] {
        SetupEvent::Apply(applied) => {
            assert_eq!(applied.start.fen(), fixture.flow.borrow().snapshot().fen);
            assert!(!applied.flipped);
        }
        other => panic!("unexpected event {other:?}"),
    }
}

#[gpui::test]
async fn edit_position_shows_banner_and_asks_before_removing_moves(cx: &mut TestAppContext) {
    let flow = SetupPositionFlow::edit_game(&shakmaty::Chess::new(), true, true);
    let (fixture, visual) = open(cx, flow, OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Edit position",
            "Editing the shown position",
            "Apply position",
        ],
    );
    assert!(visual.debug_bounds("setup-in-place-banner").is_some());
    click(visual, "setup-apply");
    assert!(fixture.events.borrow().is_empty());
    assert!(visual.debug_bounds("setup-confirm").is_some());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["Replace the moves?", "Replace moves", "Keep editing"],
    );
    click(visual, "setup-confirm-cancel");
    assert!(visual.debug_bounds("setup-confirm").is_none());
    assert!(fixture.events.borrow().is_empty());
    click(visual, "setup-apply");
    click(visual, "setup-confirm-apply");
    assert!(matches!(
        fixture.events.borrow().as_slice(),
        [SetupEvent::Apply(_)]
    ));
    assert!(fixture.flow.borrow().snapshot().flipped);
}

#[gpui::test]
async fn cancel_button_and_escape_report_cancel_without_apply(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    click(visual, "setup-cancel");
    assert_eq!(fixture.events.borrow().as_slice(), &[SetupEvent::Cancel]);

    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    focus_board(&fixture.view, visual);
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert_eq!(fixture.events.borrow().as_slice(), &[SetupEvent::Cancel]);
    assert!(!fixture.flow.borrow().snapshot().confirm_apply);
}

#[gpui::test]
async fn palette_click_drag_board_drag_remove_and_right_click_edit_without_legal_moves(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    let orientation = Orientation::WhiteBottom;
    click(visual, "setup-piece-Q");
    assert_eq!(
        fixture.flow.borrow().snapshot().brush,
        Some(Piece {
            color: Color::White,
            role: Role::Queen
        })
    );
    click_square(visual, orientation, Square::E4);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::E4),
        Some(Piece {
            color: Color::White,
            role: Role::Queen
        })
    );
    click(visual, "setup-erase");
    click_square(visual, orientation, Square::E4);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::E4),
        None
    );
    drag_board_square(visual, orientation, Square::E2, Square::E4);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::E4),
        Some(Piece {
            color: Color::White,
            role: Role::Pawn
        })
    );
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::E2),
        None
    );
    drag_board_square(visual, orientation, Square::E4, Square::D5);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::D5),
        Some(Piece {
            color: Color::White,
            role: Role::Pawn
        })
    );
    let board = bounds(visual, "setup-board-hit");
    let outside = point(board.origin.x - px(40.0), board.origin.y + px(40.0));
    let from = square_center(visual, orientation, Square::D5);
    drag(visual, from, outside);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::D5),
        None
    );
    let target = square_center(visual, orientation, Square::D1);
    visual.simulate_mouse_down(target, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(target, MouseButton::Right, Modifiers::none());
    draw(visual);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::D1),
        None
    );
    click(visual, "setup-piece-N");
    click_square(visual, orientation, Square::D1);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::D1),
        Some(Piece {
            color: Color::White,
            role: Role::Knight
        })
    );
}

#[gpui::test]
async fn palette_drag_places_a_piece_on_the_board(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    let start = bounds(visual, "setup-piece-R").center();
    let end = square_center(visual, Orientation::WhiteBottom, Square::A4);
    drag(visual, start, end);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::A4),
        Some(Piece {
            color: Color::White,
            role: Role::Rook
        })
    );
}

#[gpui::test]
async fn controls_start_clear_flip_turn_castling_and_en_passant(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    click(visual, "setup-side-b");
    assert_eq!(
        fixture.flow.borrow().snapshot().position.turn(),
        Color::Black
    );
    click(visual, "setup-flip");
    assert!(fixture.flow.borrow().snapshot().flipped);
    click(visual, "setup-castle-K");
    assert!(!fixture.flow.borrow().snapshot().castling[0].enabled);
    click(visual, "setup-clear");
    assert_eq!(
        fixture.flow.borrow().snapshot().fen,
        "8/8/8/8/8/8/8/8 w - - 0 1"
    );
    assert_eq!(
        fixture.flow.borrow().snapshot().brush,
        Some(shakmaty::Color::White.king())
    );
    click(visual, "setup-start");
    assert_eq!(
        fixture.flow.borrow().snapshot().fen,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
    type_into(visual, "setup-fen-wrap", "4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1");
    click(visual, "setup-en-passant-select");
    assert!(visual.debug_bounds("setup-en-passant-menu").is_some());
    assert!(visual.debug_bounds("setup-en-passant-option-d6").is_some());
    assert!(visual.debug_bounds("setup-en-passant-option-e6").is_none());
    click(visual, "setup-en-passant-option-d6");
    assert_eq!(
        fixture.flow.borrow().snapshot().ep_square,
        Some("d6".parse().unwrap())
    );
    assert!(visual.debug_bounds("setup-en-passant-menu").is_none());
    click(visual, "setup-en-passant-select");
    click(visual, "setup-halfmove-wrap");
    assert!(visual.debug_bounds("setup-en-passant-menu").is_none());
}

#[gpui::test]
async fn keyboard_board_cursor_enter_delete_and_one_palette_tab_stop(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    focus_board(&fixture.view, visual);
    visual.simulate_keystrokes("right");
    visual.simulate_keystrokes("up");
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at("b2".parse::<Square>().unwrap()),
        Some(Piece {
            color: Color::White,
            role: Role::Pawn
        })
    );
    visual.simulate_keystrokes("delete");
    draw(visual);
    assert_eq!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at("b2".parse::<Square>().unwrap()),
        None
    );

    focus_board(&fixture.view, visual);
    visual.update(|window, cx| window.focus_next(cx));
    draw(visual);
    let palette_focus = fixture
        .view
        .read_with(visual, |view, _| view.palette_focus.clone());
    assert!(is_focused(&palette_focus, visual));
    visual.simulate_keystrokes("right");
    draw(visual);
    assert_eq!(
        fixture.flow.borrow().snapshot().brush,
        Some(Piece {
            color: Color::Black,
            role: Role::King
        })
    );
    visual.update(|window, cx| window.focus_next(cx));
    draw(visual);
    assert!(!is_focused(&palette_focus, visual));

    click_square(visual, Orientation::WhiteBottom, Square::E4);
    assert!(
        fixture
            .flow
            .borrow()
            .snapshot()
            .position
            .piece_at(Square::E4)
            .is_some()
    );
}

#[gpui::test]
async fn fen_typing_updates_board_invalid_text_stays_and_board_updates_fen(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    let custom = "4k3/8/8/8/8/8/8/4K3 b - - 4 12";
    type_into(visual, "setup-fen-wrap", custom);
    let snapshot = fixture.flow.borrow().snapshot();
    assert_eq!(snapshot.fen, custom);
    assert_eq!(snapshot.position.turn(), Color::Black);
    assert_eq!(snapshot.halfmove_text, "4");
    assert_eq!(snapshot.fullmove_text, "12");

    let invalid = "8/8/8/8/8/8/8/8 w - - 0 1";
    type_into(visual, "setup-fen-wrap", invalid);
    let snapshot = fixture.flow.borrow().snapshot();
    assert_eq!(snapshot.fen, custom);
    assert_eq!(
        snapshot.fen_error,
        Some(FenError::Illegal(vec![
            PositionProblem::EmptyBoard,
            PositionProblem::MissingKing
        ]))
    );
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, cx| view.inputs.fen.read(cx).text()),
        invalid
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["The board is empty.", "A king is missing."]);
    click(visual, "setup-flip");
    let snapshot = fixture.flow.borrow().snapshot();
    assert_eq!(snapshot.fen, custom);
    assert!(snapshot.flipped);

    click(visual, "setup-clear");
    assert_eq!(
        fixture.flow.borrow().snapshot().fen,
        "8/8/8/8/8/8/8/8 w - - 0 1"
    );
    click(visual, "setup-piece-P");
    click_square(visual, Orientation::BlackBottom, Square::E4);
    let snapshot = fixture.flow.borrow().snapshot();
    assert!(snapshot.fen.starts_with("8/8/8/8/4P3/"), "{}", snapshot.fen);
}

#[gpui::test]
async fn numeric_fields_update_fen_and_report_invalid_drafts(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    type_into(visual, "setup-halfmove-wrap", "4");
    type_into(visual, "setup-fullmove-wrap", "12");
    let snapshot = fixture.flow.borrow().snapshot();
    assert!(snapshot.fen.ends_with(" - 4 12"));
    assert!(snapshot.can_apply);
    type_into(visual, "setup-halfmove-wrap", "4x");
    assert_eq!(
        fixture.flow.borrow().snapshot().issues,
        vec![SetupIssue::InvalidHalfmove]
    );
    assert!(!fixture.flow.borrow().snapshot().can_apply);
    assert_contains(
        &a11y(visual),
        &["The halfmove clock must be a whole number."],
    );
    click(visual, "setup-apply");
    assert!(fixture.events.borrow().is_empty());
    type_into(visual, "setup-halfmove-wrap", "4");
    type_into(visual, "setup-fullmove-wrap", "0");
    assert_eq!(
        fixture.flow.borrow().snapshot().issues,
        vec![SetupIssue::InvalidFullmove]
    );
    assert!(fixture.flow.borrow().snapshot().fen.ends_with(" - 4 0"));
}

#[gpui::test]
async fn opening_search_loads_an_opening_through_the_shared_widget(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    type_into(visual, "setup-opening-wrap", "bongcloud");
    assert!(visual.debug_bounds("setup-opening-options").is_some());
    let tree = a11y(visual);
    assert_contains(&tree, &["C20 Bongcloud Attack"]);
    assert_eq!(aria_selected(visual, "setup-opening-option-0"), Some(false));
    visual.simulate_keystrokes("down");
    draw(visual);
    assert_eq!(aria_selected(visual, "setup-opening-option-0"), Some(true));
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert!(visual.debug_bounds("setup-opening-options").is_none());
    let snapshot = fixture.flow.borrow().snapshot();
    assert!(snapshot.can_apply);
    assert_ne!(
        snapshot.fen,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, cx| view.inputs.fen.read(cx).text()),
        snapshot.fen
    );
    assert_contains(&a11y(visual), &["Bongcloud Attack"]);

    type_into(visual, "setup-opening-wrap", "sicilian");
    assert!(visual.debug_bounds("setup-opening-options").is_some());
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("setup-opening-options").is_none());
    type_into(visual, "setup-opening-wrap", "sicilian");
    let option = bounds(visual, "setup-opening-option-0").center();
    visual.simulate_click(option, Modifiers::none());
    draw(visual);
    assert!(visual.debug_bounds("setup-opening-options").is_none());
    assert_ne!(
        fixture.flow.borrow().snapshot().fen,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
}

#[gpui::test]
async fn escape_closes_confirm_and_opening_before_cancelling(cx: &mut TestAppContext) {
    let flow = SetupPositionFlow::edit_game(&shakmaty::Chess::new(), true, false);
    let (_fixture, visual) = open(cx, flow, OpenOptions::default());
    click(visual, "setup-apply");
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("setup-confirm").is_none());

    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    type_into(visual, "setup-opening-wrap", "bongcloud");
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("setup-opening-options").is_none());
    assert!(fixture.events.borrow().is_empty());
}

#[gpui::test]
async fn german_texts_and_validation_messages_are_translated(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, SetupPositionFlow::new_game(), OpenOptions::default());
    visual.update(|_, cx| Language::German.apply(cx));
    fixture.view.update(visual, |_, cx| cx.notify());
    draw(visual);
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Position einrichten",
            "Figuren",
            "Am Zug",
            "Rochade-Rechte",
            "Halbzugzähler",
            "Zugnummer",
            "Grundstellung",
            "Leeren",
            "Drehen",
            "Position übernehmen",
            "Abbrechen",
            "Gültige Position",
        ],
    );
    click(visual, "setup-clear");
    assert_contains(&a11y(visual), &["Das Brett ist leer.", "Ein König fehlt."]);
}

#[gpui::test]
async fn layouts_keep_key_controls_visible_or_reachable_at_three_sizes(cx: &mut TestAppContext) {
    for (width, height, stacked) in [
        (1280.0, 800.0, false),
        (1000.0, 650.0, false),
        (640.0, 480.0, true),
    ] {
        let (_fixture, visual) = open(
            cx,
            SetupPositionFlow::new_game(),
            OpenOptions {
                dark: false,
                width,
                height,
            },
        );
        draw(visual);
        let root = bounds(visual, "setup-position");
        let board = bounds(visual, "setup-board-hit");
        let controls = bounds(visual, "setup-controls");
        let palette = bounds(visual, "setup-palette");
        assert!(f32::from(board.size.width) > 150.0);
        assert!(f32::from(controls.size.width) > 100.0);
        assert!(f32::from(palette.size.width) > 100.0);
        assert!(f32::from(root.size.width) + 1.0 >= width);
        if stacked {
            assert!(
                f32::from(controls.origin.y) >= f32::from(board.origin.y + board.size.height),
                "{width}x{height} controls should sit below the board"
            );
        } else {
            assert!(
                f32::from(controls.origin.x) >= f32::from(board.origin.x + board.size.width),
                "{width}x{height} controls should sit beside the board"
            );
        }
    }
    assert!(!SetupLayout::for_size(1280.0, 800.0).stacked);
    assert!(SetupLayout::for_size(640.0, 480.0).stacked);
}

#[test]
fn every_validation_message_has_english_and_german_text() {
    let issues = [
        SetupIssue::InvalidHalfmove,
        SetupIssue::InvalidFullmove,
        SetupIssue::Position(PositionProblem::EmptyBoard),
        SetupIssue::Position(PositionProblem::MissingKing),
        SetupIssue::Position(PositionProblem::TooManyKings),
        SetupIssue::Position(PositionProblem::PawnsOnBackrank),
        SetupIssue::Position(PositionProblem::InvalidCastlingRights),
        SetupIssue::Position(PositionProblem::InvalidEnPassantSquare),
        SetupIssue::Position(PositionProblem::OppositeCheckInCheck),
        SetupIssue::Position(PositionProblem::ImpossibleCheck),
        SetupIssue::Position(PositionProblem::TooMuchMaterial),
        SetupIssue::Position(PositionProblem::Variant),
    ];
    for issue in &issues {
        assert!(!issue_text(Language::English, issue).is_empty());
        assert!(!issue_text(Language::German, issue).is_empty());
    }
    let problems = [
        FenProblem::InvalidFen,
        FenProblem::InvalidBoard,
        FenProblem::InvalidPocket,
        FenProblem::InvalidTurn,
        FenProblem::InvalidCastling,
        FenProblem::InvalidEnPassantSquare,
        FenProblem::InvalidHalfmoveClock,
        FenProblem::InvalidFullmoves,
    ];
    for problem in problems {
        let error = FenError::Syntax(problem);
        assert!(!fen_error_text(Language::English, &error).is_empty());
        assert!(!fen_error_text(Language::German, &error).is_empty());
    }
    let illegal = FenError::Illegal(vec![PositionProblem::EmptyBoard]);
    assert_eq!(
        fen_error_text(Language::English, &illegal),
        "The board is empty."
    );
}

#[test]
fn layout_breakpoint_and_first_frame_are_stable() {
    let wide = SetupLayout::for_size(1000.0, 650.0);
    assert!(!wide.stacked);
    assert!(wide.board_side <= 560.0);
    assert!(wide.board_side >= 220.0);
    let stack = SetupLayout::for_size(640.0, 480.0);
    assert!(stack.stacked);
    assert!(stack.board_side <= 440.0);
}
