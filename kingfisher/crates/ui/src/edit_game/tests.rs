mod enter_comment;
mod open_menu;
mod play_moves;
mod press_keys;
mod render_board;
mod render_notation;
mod sync_scroll;

use super::build_notation_rows::RowKind;
use super::render_context_menu::ContextMenuRequest;
use super::{
    Command, CommandId, EditGameEvent, EditGameView, GameAccess, GameSnapshot, PendingScroll,
    board_orientation,
};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation, ShapeColor};
use crate::enter_move::{Intent, Premove};
use crate::translate_text::Language;
use gpui::{
    Context, Entity, FocusHandle, Focusable, IntoElement, Modifiers, MouseButton, Render,
    TestAppContext, VisualTestContext, Window, point, prelude::*, px, size,
};
use kingfisher_app::edit_game::{EditedGame, Orientation};
use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId, StartPosition, Step};
use kingfisher_domain::parse_pgn::parse_game;
use shakmaty::Square;
use shakmaty::san::SanPlus;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
mod copy_game;
mod enter_tags;

const GAME: &str = r#"[Event "Test"]
[White "Garry Kasparov"]
[Black "Veselin Topalov"]
[WhiteElo "2812"]
[BlackElo "2701"]
[Result "1-0"]

1. e4 {King pawn} e5 (1... c5 2. Nf3 d6 (2... Nc6)) 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 1-0
"#;

struct Fixture {
    game: Rc<RefCell<EditedGame>>,
    view: Entity<EditGameView>,
    events: Rc<RefCell<Vec<EditGameEvent>>>,
}

fn open<'a>(cx: &'a mut TestAppContext, pgn: &str) -> (Fixture, &'a mut VisualTestContext) {
    open_edited(cx, EditedGame::from_tree(parse_game(pgn).tree))
}

fn open_edited(cx: &mut TestAppContext, game: EditedGame) -> (Fixture, &mut VisualTestContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let game = Rc::new(RefCell::new(game));
    let access = test_access(Rc::clone(&game));
    let events = Rc::new(RefCell::new(Vec::new()));
    let events_handle = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = EditGameView::new(access, cx);
        let events_handle = Rc::clone(&events_handle);
        view.set_event_handler(move |event, _| events_handle.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.run_until_parked();
    focus_board(visual);
    (Fixture { game, view, events }, visual)
}

fn test_access(game: Rc<RefCell<EditedGame>>) -> GameAccess {
    let reader = Rc::clone(&game);
    GameAccess::new(
        move |_| Some(GameSnapshot::capture(&reader.borrow())),
        move |_, change| {
            let mut guard = game.borrow_mut();
            change(&mut guard);
            Some(GameSnapshot::capture(&guard))
        },
    )
}

fn leak_id(id: String) -> &'static str {
    Box::leak(id.into_boxed_str())
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn square(name: &str) -> Square {
    name.parse().unwrap_or(Square::A1)
}

fn board_bounds(visual: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    visual
        .debug_bounds("enter-move-hit")
        .expect("the board has bounds")
}

fn square_point(
    visual: &mut VisualTestContext,
    orientation: BoardOrientation,
    square: Square,
) -> gpui::Point<gpui::Pixels> {
    let bounds = board_bounds(visual);
    let side = f32::from(bounds.size.width);
    let geometry = BoardGeometry::new(side, orientation);
    let (x, y) = geometry
        .square_center(square)
        .unwrap_or((side / 2.0, side / 2.0));
    point(bounds.origin.x + px(x), bounds.origin.y + px(y))
}

fn click_square(visual: &mut VisualTestContext, orientation: BoardOrientation, name: &str) {
    let position = square_point(visual, orientation, square(name));
    visual.simulate_click(position, Modifiers::none());
}

fn focus_board(visual: &mut VisualTestContext) {
    click_square(visual, BoardOrientation::WhiteBottom, "d4");
}

fn list_row_point(visual: &mut VisualTestContext, row: usize) -> gpui::Point<gpui::Pixels> {
    let bounds = visual
        .debug_bounds("edit-notation-list-box")
        .expect("move list bounds");
    point(
        bounds.origin.x + px(40.0),
        bounds.origin.y + px(row as f32 * 28.0 + 14.0),
    )
}

fn click_row(visual: &mut VisualTestContext, row: usize) {
    let position = list_row_point(visual, row);
    visual.simulate_click(position, Modifiers::none());
}

fn row_of_node(fixture: &Fixture, visual: &mut VisualTestContext, node: NodeId) -> usize {
    fixture
        .view
        .read_with(visual, |view, _| view.row_index.get(&node).copied())
        .unwrap_or_else(|| {
            panic!(
                "node {node} has no row in {:?}",
                fixture.view.read_with(visual, |view, _| view
                    .rows
                    .iter()
                    .map(|row| row.node)
                    .collect::<Vec<_>>())
            )
        })
}

fn node_named(game: &EditedGame, san: &str) -> NodeId {
    let tree = game.tree();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.node(id) else {
            continue;
        };
        if let Some(Step::Move(mv)) = node.step() {
            let parent = node
                .parent()
                .and_then(|parent| tree.node(parent))
                .map(|item| item.position())
                .unwrap_or_else(|| tree.start().position());
            if SanPlus::from_move(parent.clone(), mv).to_string() == san {
                return id;
            }
        }
        pending.extend(node.children().iter().rev().copied());
    }
    tree.root()
}

fn comments_of(fixture: &Fixture, node: NodeId) -> Vec<String> {
    fixture
        .game
        .borrow()
        .tree()
        .node(node)
        .map(|node| node.comments().to_vec())
        .unwrap_or_default()
}

fn select_path(fixture: &Fixture) -> Vec<usize> {
    fixture.game.borrow().selected_path()
}

fn play_squares(visual: &mut VisualTestContext, from: &str, to: &str) {
    let orientation = BoardOrientation::WhiteBottom;
    click_square(visual, orientation, from);
    click_square(visual, orientation, to);
}

fn right_drag(visual: &mut VisualTestContext, from: &str, to: &str) {
    let orientation = BoardOrientation::WhiteBottom;
    let start = square_point(visual, orientation, square(from));
    let end = square_point(visual, orientation, square(to));
    visual.simulate_mouse_down(start, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_move(end, Some(MouseButton::Right), Modifiers::none());
    visual.simulate_mouse_up(end, MouseButton::Right, Modifiers::none());
}

fn right_circle(visual: &mut VisualTestContext, at: &str) {
    let point = square_point(visual, BoardOrientation::WhiteBottom, square(at));
    visual.simulate_mouse_down(point, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(point, MouseButton::Right, Modifiers::none());
}

fn glyph_present(fixture: &Fixture, node: NodeId, nag: u8) -> bool {
    fixture
        .game
        .borrow()
        .tree()
        .node(node)
        .is_some_and(|node| node.glyphs().iter().any(|glyph| glyph.0 == nag))
}

fn right_click_row(visual: &mut VisualTestContext, row: usize) {
    let position = list_row_point(visual, row);
    visual.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
}

fn menu_item_center(visual: &mut VisualTestContext, id: &'static str) -> gpui::Point<gpui::Pixels> {
    visual.debug_bounds(id).expect("menu item").center()
}

fn select_via_reload(fixture: &Fixture, visual: &mut VisualTestContext, node: NodeId) {
    assert!(fixture.game.borrow_mut().go_to(node));
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
}

fn long_null_game(moves: usize) -> EditedGame {
    let mut tree = GameTree::new(StartPosition::standard());
    let mut parent = tree.root();
    for _ in 0..moves {
        let Ok(child) = tree.add_step(parent, Step::Null) else {
            break;
        };
        parent = child;
    }
    EditedGame::from_tree(tree)
}

fn missing_access() -> GameAccess {
    GameAccess::new(|_| None, |_, _| None)
}

fn snapshot_state_access(state: Rc<RefCell<GameSnapshot>>) -> GameAccess {
    let reader = Rc::clone(&state);
    GameAccess::new(
        move |_| Some(reader.borrow().clone()),
        move |_, change| {
            change(&mut EditedGame::new());
            Some(state.borrow().clone())
        },
    )
}

fn open_comment_with_text(visual: &mut VisualTestContext, text: &str) {
    visual.simulate_keystrokes("d");
    visual.simulate_input(text);
}

fn reload_path(fixture: &Fixture, visual: &mut VisualTestContext, path: &[usize]) {
    fixture.game.borrow_mut().go_to_path(path);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
}

fn a11y_tree(visual: &mut VisualTestContext) -> serde_json::Value {
    visual.update(|window, _| window.refresh());
    let text = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree");
    serde_json::from_str(&text).expect("json tree")
}
