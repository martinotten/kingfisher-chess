use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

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

fn root_children(game: &EditedGame) -> Vec<NodeId> {
    game.tree()
        .children(game.tree().root())
        .map(|children| children.to_vec())
        .unwrap_or_default()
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

fn assert_opening_a11y(visual: &mut VisualTestContext) {
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("edit-notation-list-box").is_some());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree");
    for text in [
        "\"label\": \"Game editor\"",
        "Garry Kasparov",
        "Veselin Topalov",
        "(2812)",
        "King pawn",
        "Move 1. e4",
        "Move Nc6",
        "Unread text: Zx9",
        "Result: 1-0",
    ] {
        assert!(tree.contains(text), "missing {text} in {tree}");
    }
}

fn command_key(commands: &[Command], id: CommandId) -> Option<&'static str> {
    commands
        .iter()
        .find(|command| command.id == id)
        .map(|command| command.key.keys)
}

fn assert_command_table(fixture: &Fixture, visual: &mut VisualTestContext) {
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    let flip = commands
        .iter()
        .find(|command| command.id == CommandId::Flip)
        .expect("flip command");
    assert_eq!(flip.key.keys, "F");
    assert!(flip.enabled);
    for (id, expected) in [
        (CommandId::PreviousVariation, "X"),
        (CommandId::NextVariation, "C"),
        (CommandId::Comment, "D"),
        (CommandId::VariationStart, "Up"),
        (CommandId::VariationEnd, "Down"),
        (CommandId::PreviousBranchingPoint, "Shift+Left"),
        (CommandId::NextBranchingPoint, "Shift+Right"),
        (CommandId::Start, "Home, Shift+Up"),
        (CommandId::End, "End, Shift+Down"),
    ] {
        assert_eq!(command_key(&commands, id), Some(expected), "{id:?}");
    }
    let names = commands.iter().map(|c| c.name).collect::<Vec<_>>();
    assert!(names.contains(&"Delete from here"));
    assert_eq!(fixture.game.borrow().selected_path(), Vec::<usize>::new());
}

#[gpui::test]
async fn editor_board_file_labels_keep_bottom_margin(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let prefix = fixture.view.read_with(visual, |view, cx| {
        view.board.read(cx).board_prefix().to_string()
    });
    let board_id = format!("{prefix}-board");
    let board_bounds = visual
        .debug_bounds(leak_id(board_id.clone()))
        .expect("editor board bounds");
    let board_bottom = f32::from(board_bounds.origin.y + board_bounds.size.height);
    for column in 0..8 {
        let selector = leak_id(format!("{board_id}-file-{column}"));
        let label = visual.debug_bounds(selector).expect("editor file label");
        let bottom = f32::from(label.origin.y + label.size.height);
        assert!(
            bottom <= board_bottom - 1.0,
            "file {column}: bottom {bottom} vs board {board_bottom}"
        );
    }
}

#[gpui::test]
async fn opening_a_game_shows_board_players_moves_comments_and_unread_text(
    cx: &mut TestAppContext,
) {
    let pgn = GAME.replace("1-0\n", "Zx9 1-0\n");
    let (fixture, visual) = open(cx, &pgn);
    assert_opening_a11y(visual);
    assert_command_table(&fixture, visual);
    let label = crate::translate_text::translate(Language::English, "edit.view.label");
    assert_eq!(label, "Game editor");
}

fn navigate_with_list_keys(fixture: &Fixture, visual: &mut VisualTestContext) {
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e4_row = row_of_node(fixture, visual, e4);
    click_row(visual, e4_row);
    assert_eq!(select_path(fixture), vec![0]);
    visual.simulate_keystrokes("right");
    assert_eq!(select_path(fixture), vec![0, 0]);
    visual.simulate_keystrokes("c");
    assert_eq!(select_path(fixture), vec![0, 1]);
    visual.simulate_keystrokes("x");
    assert_eq!(select_path(fixture), vec![0, 0]);
    visual.simulate_keystrokes("left");
    assert_eq!(select_path(fixture), vec![0]);
}

#[gpui::test]
async fn clicking_and_keys_select_moves_navigate_variations_and_flip(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    navigate_with_list_keys(&fixture, visual);
    visual.simulate_keystrokes("end");
    assert_eq!(select_path(&fixture), vec![0, 0, 0, 0, 0, 0, 0, 0]);
    visual.simulate_keystrokes("home");
    assert_eq!(select_path(&fixture), Vec::<usize>::new());
    visual.simulate_keystrokes("right");
    assert_eq!(
        fixture.game.borrow().selected(),
        node_named(&fixture.game.borrow(), "e4")
    );
    visual.simulate_keystrokes("f");
    assert_eq!(fixture.game.borrow().orientation(), Orientation::Black);
    visual.simulate_keystrokes("f");
    assert_eq!(fixture.game.borrow().orientation(), Orientation::White);
    assert!(
        fixture
            .events
            .borrow()
            .contains(&EditGameEvent::PositionChanged)
    );
    assert_eq!(
        board_orientation(Orientation::White),
        BoardOrientation::WhiteBottom
    );
    assert_eq!(
        board_orientation(Orientation::Black),
        BoardOrientation::BlackBottom
    );
}

fn play_squares(visual: &mut VisualTestContext, from: &str, to: &str) {
    let orientation = BoardOrientation::WhiteBottom;
    click_square(visual, orientation, from);
    click_square(visual, orientation, to);
}

#[gpui::test]
async fn board_moves_play_main_line_and_become_a_variation_when_needed(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 *");
    play_squares(visual, "e2", "e4");
    assert_eq!(select_path(&fixture), vec![0]);
    visual.simulate_keystrokes("home");
    play_squares(visual, "d2", "d4");
    assert_eq!(select_path(&fixture), vec![1]);
    assert_eq!(root_children(&fixture.game.borrow()).len(), 2);
    visual.simulate_keystrokes("home");
    play_squares(visual, "e2", "e4");
    assert_eq!(select_path(&fixture), vec![0]);
    assert_eq!(root_children(&fixture.game.borrow()).len(), 2);
    assert!(
        fixture
            .events
            .borrow()
            .contains(&EditGameEvent::ContentChanged)
    );
    assert_eq!(fixture.game.borrow().selected_path(), vec![0]);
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

#[gpui::test]
async fn right_drag_and_circle_shapes_are_stored_in_the_selected_move(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    right_drag(visual, "e2", "e4");
    let comments = comments_of(&fixture, selected);
    assert!(
        comments.iter().any(|text| text.contains("[%cal Ge2e4]")),
        "{comments:?}"
    );
    right_circle(visual, "d4");
    let comments = comments_of(&fixture, selected);
    assert!(
        comments.iter().any(|text| text.contains("[%csl Gd4]")),
        "{comments:?}"
    );
    let arrows = fixture
        .view
        .read_with(visual, |view, cx| view.board.read(cx).state().arrows.len());
    assert_eq!(arrows, 1);
    right_drag(visual, "e2", "e4");
    let comments = comments_of(&fixture, selected);
    assert!(
        !comments.iter().any(|text| text.contains("e2e4")),
        "{comments:?}"
    );
}

fn glyph_present(fixture: &Fixture, node: NodeId, nag: u8) -> bool {
    fixture
        .game
        .borrow()
        .tree()
        .node(node)
        .is_some_and(|node| node.glyphs().iter().any(|glyph| glyph.0 == nag))
}

fn assert_glyph_cycle(fixture: &Fixture, visual: &mut VisualTestContext, selected: NodeId) {
    for (key, nag) in [("1", 3u8), ("2", 1), ("3", 5), ("4", 6), ("5", 2), ("6", 4)] {
        visual.simulate_keystrokes(key);
        assert!(
            glyph_present(fixture, selected, nag),
            "key {key} adds glyph {nag}"
        );
        visual.simulate_keystrokes(key);
        assert!(
            !glyph_present(fixture, selected, nag),
            "key {key} removes glyph {nag}"
        );
    }
}

#[gpui::test]
async fn glyph_keys_toggle_annotations_delete_and_undo_redo(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    assert_glyph_cycle(&fixture, visual, selected);
    visual.simulate_keystrokes("1");
    visual.simulate_keystrokes("delete");
    assert_eq!(
        fixture.game.borrow().selected(),
        fixture.game.borrow().tree().root()
    );
    visual.simulate_keystrokes("ctrl-z");
    assert_eq!(fixture.game.borrow().selected(), selected);
    assert!(fixture.game.borrow().tree().node(selected).is_some());
    visual.simulate_keystrokes("ctrl-shift-z");
    assert_eq!(
        fixture.game.borrow().selected(),
        fixture.game.borrow().tree().root()
    );
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    let redo = commands
        .iter()
        .find(|c| c.id == CommandId::Redo)
        .expect("redo");
    assert_eq!(redo.key.keys, "Main+Shift+Z");
}

fn right_click_row(visual: &mut VisualTestContext, row: usize) {
    let position = list_row_point(visual, row);
    visual.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
}

fn menu_item_center(visual: &mut VisualTestContext, id: &'static str) -> gpui::Point<gpui::Pixels> {
    visual.debug_bounds(id).expect("menu item").center()
}

fn assert_menu_a11y(visual: &mut VisualTestContext) {
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree");
    for text in ["Move actions", "Make main line", "Brilliant (!!)"] {
        assert!(tree.contains(text), "{tree}");
    }
}

#[gpui::test]
async fn mouse_context_menu_promotes_and_makes_main_line(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let c5 = node_named(&fixture.game.borrow(), "c5");
    let c5_row = row_of_node(&fixture, visual, c5);
    right_click_row(visual, c5_row);
    assert!(visual.debug_bounds("edit-context-menu").is_some());
    assert_menu_a11y(visual);
    let item = menu_item_center(visual, "edit-menu-make-main");
    visual.simulate_click(item, Modifiers::none());
    let parent = fixture
        .game
        .borrow()
        .tree()
        .node(c5)
        .and_then(|node| node.parent())
        .unwrap_or(fixture.game.borrow().tree().root());
    let first = fixture
        .game
        .borrow()
        .tree()
        .children(parent)
        .and_then(|children| children.first().copied());
    assert_eq!(first, Some(c5));
    assert!(visual.debug_bounds("edit-context-menu").is_none());
}

fn select_via_reload(fixture: &Fixture, visual: &mut VisualTestContext, node: NodeId) {
    assert!(fixture.game.borrow_mut().go_to(node));
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
}

#[gpui::test]
async fn keyboard_context_menu_closes_with_escape_and_deletes_with_enter(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let e4 = node_named(&fixture.game.borrow(), "e4");
    select_via_reload(&fixture, visual, e4);
    let e4_row = row_of_node(&fixture, visual, e4);
    click_row(visual, e4_row);
    visual.simulate_keystrokes("shift-f10");
    assert!(visual.debug_bounds("edit-context-menu").is_some());
    visual.simulate_keystrokes("escape");
    assert!(visual.debug_bounds("edit-context-menu").is_none());
    visual.simulate_keystrokes("shift-f10");
    visual.simulate_keystrokes("down down enter");
    assert!(visual.debug_bounds("edit-context-menu").is_none());
    assert_eq!(
        fixture.game.borrow().selected(),
        fixture.game.borrow().tree().root()
    );
    assert!(comments_of(&fixture, e4).is_empty());
}

#[gpui::test]
async fn keyboard_context_menu_opens_at_the_selected_row(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e4_row = row_of_node(&fixture, visual, e4);
    select_via_reload(&fixture, visual, e4);
    click_row(visual, e4_row);
    draw(visual);
    visual.simulate_keystrokes("shift-f10");
    let root = visual.debug_bounds("edit-game-view").expect("root bounds");
    let row_bounds = visual
        .debug_bounds(leak_id(format!("edit-notation-row-{e4_row}")))
        .expect("row bounds");
    let menu = visual
        .debug_bounds("edit-context-menu")
        .expect("menu bounds");
    let expected_x = row_bounds.origin.x - root.origin.x;
    let expected_y = row_bounds.origin.y - root.origin.y;
    let menu_x = menu.origin.x - root.origin.x;
    let menu_y = menu.origin.y - root.origin.y;
    assert!(
        (menu_x - expected_x).abs() <= px(1.0),
        "menu x {menu_x} row {expected_x}"
    );
    assert!(
        (menu_y - expected_y).abs() <= px(1.0),
        "menu y {menu_y} row {expected_y}"
    );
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

fn scroll_row_near_list_bottom(fixture: &Fixture, visual: &mut VisualTestContext, row: usize) {
    let list = visual
        .debug_bounds("edit-notation-list-box")
        .expect("list bounds");
    let visible = (f32::from(list.size.height) / 28.0).floor() as usize;
    let start = row.saturating_sub(visible.saturating_sub(1));
    fixture.view.update(visual, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: start,
            offset_in_item: px(0.0),
        });
        cx.notify();
    });
    for _ in 0..3 {
        visual.run_until_parked();
        draw(visual);
    }
}

fn assert_row_inside_list(visual: &mut VisualTestContext, row_id: &'static str, context: &str) {
    let list = visual
        .debug_bounds("edit-notation-list-box")
        .expect("list bounds");
    let row_bounds = visual.debug_bounds(row_id).expect(context);
    assert!(
        row_bounds.origin.y + row_bounds.size.height <= list.origin.y + list.size.height + px(1.0),
        "{context}: row below list {row_bounds:?} {list:?}"
    );
    assert!(
        row_bounds.origin.y >= list.origin.y - px(1.0),
        "{context}: row above list {row_bounds:?} {list:?}"
    );
}

#[gpui::test]
async fn selected_row_stays_fully_visible_when_comment_editor_opens(cx: &mut TestAppContext) {
    let (fixture, visual) = open_edited(cx, long_null_game(120));
    focus_board(visual);
    visual.simulate_keystrokes("end");
    for _ in 0..3 {
        visual.run_until_parked();
        draw(visual);
    }
    let selected = fixture.game.borrow().selected();
    let row = row_of_node(&fixture, visual, selected);
    let row_id = leak_id(format!("edit-notation-row-{row}"));
    scroll_row_near_list_bottom(&fixture, visual, row);
    assert_row_inside_list(visual, row_id, "before comment editor");
    visual.simulate_keystrokes("d");
    for _ in 0..4 {
        visual.run_until_parked();
        draw(visual);
    }
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    assert_row_inside_list(visual, row_id, "after comment editor opens");
}

struct KeyClaimLine {
    focus: FocusHandle,
    keys: Rc<RefCell<Vec<String>>>,
    context: &'static str,
}

impl KeyClaimLine {
    fn new(context: &'static str, cx: &mut Context<Self>) -> Self {
        Self {
            context,
            focus: cx.focus_handle().tab_stop(true).tab_index(0),
            keys: Rc::new(RefCell::new(Vec::new())),
        }
    }
}

impl Focusable for KeyClaimLine {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for KeyClaimLine {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
            .id("key-claim-line")
            .track_focus(&self.focus)
            .key_context(self.context)
            .on_key_down(cx.listener(|line, event: &gpui::KeyDownEvent, _, _| {
                line.keys.borrow_mut().push(event.keystroke.key.clone());
            }))
            .child("line")
    }
}

#[gpui::test]
async fn analysis_line_context_keeps_arrows_from_the_game_view(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let stub = fixture.view.update(visual, |view, cx| {
        let stub = cx.new(|cx| KeyClaimLine::new("analysis_line", cx));
        view.set_analysis_panel(stub.clone().into(), cx);
        stub
    });
    draw(visual);
    let handle = stub.read_with(visual, |line, cx| line.focus_handle(cx));
    visual.update(|window, cx| window.focus(&handle, cx));
    let before = fixture.game.borrow().selected();
    visual.simulate_keystrokes("left");
    visual.simulate_keystrokes("right");
    assert_eq!(fixture.game.borrow().selected(), before);
    let keys = stub.read_with(visual, |line, _| line.keys.borrow().clone());
    assert_eq!(keys, vec!["left".to_owned(), "right".to_owned()]);
}

/// Focuses a panel content with `context`, presses `keys` and expects it to get them all.
fn assert_panel_keeps(cx: &mut TestAppContext, context: &'static str, keys: &str) {
    let (fixture, visual) = open(cx, GAME);
    let stub = fixture.view.update(visual, |view, cx| {
        let stub = cx.new(|cx| KeyClaimLine::new(context, cx));
        view.set_report_panel(stub.clone().into(), cx);
        view.show_panel(super::GamePanel::Report, cx);
        stub
    });
    draw(visual);
    let handle = stub.read_with(visual, |line, cx| line.focus_handle(cx));
    visual.update(|window, cx| window.focus(&handle, cx));
    let before = fixture.game.borrow().selected();
    visual.simulate_keystrokes(keys);
    assert_eq!(fixture.game.borrow().selected(), before, "{context}");
    let received = stub.read_with(visual, |line, _| line.keys.borrow().join(" "));
    assert_eq!(received, keys, "{context}");
    visual.simulate_keystrokes("f12");
    let received = stub.read_with(visual, |line, _| line.keys.borrow().join(" "));
    assert_eq!(received, keys, "{context} leaves F12 to the game");
}

#[gpui::test]
async fn focused_lists_keep_their_keys_from_the_game_view(cx: &mut TestAppContext) {
    assert_panel_keeps(cx, "explorer_moves", "down up end home");
    assert_panel_keeps(cx, "review_chart", "left right end home");
    assert_panel_keeps(cx, "review_mistakes", "down up pagedown pageup end home");
    assert_panel_keeps(cx, "text_input", "left 1 f x");
}

#[gpui::test]
async fn initially_selected_move_is_fully_visible(cx: &mut TestAppContext) {
    let mut game = long_null_game(120);
    game.go_to_path(&vec![0; 80]);
    let (fixture, visual) = open_edited(cx, game);
    for _ in 0..4 {
        visual.run_until_parked();
        draw(visual);
    }
    let selected = fixture.game.borrow().selected();
    let row = row_of_node(&fixture, visual, selected);
    let row_id = leak_id(format!("edit-notation-row-{row}"));
    assert_row_inside_list(visual, row_id, "initial selected row");
}

#[gpui::test]
async fn jumping_to_either_end_shows_the_selected_move(cx: &mut TestAppContext) {
    let (fixture, visual) = open_edited(cx, long_null_game(300));
    for key in ["end", "home", "right", "end"] {
        visual.simulate_keystrokes(key);
        for _ in 0..3 {
            visual.run_until_parked();
            draw(visual);
        }
        let selected = fixture.game.borrow().selected();
        if key != "home" {
            let row = row_of_node(&fixture, visual, selected);
            let row_id = leak_id(format!("edit-notation-row-{row}"));
            assert_row_inside_list(visual, row_id, key);
        }
    }
}

fn cyclic_game(fullmoves: usize) -> String {
    let mut pgn = String::from("[Result \"*\"]\n\n");
    for number in 1..=fullmoves {
        let moves = if number % 2 == 1 {
            "Nf3 Nf6 "
        } else {
            "Ng1 Ng8 "
        };
        pgn.push_str(&format!("{number}. {moves}"));
    }
    pgn.push('*');
    pgn
}

fn settle(visual: &mut VisualTestContext) {
    for _ in 0..4 {
        visual.run_until_parked();
        draw(visual);
    }
}

fn resize_to_window(visual: &mut VisualTestContext) {
    visual.simulate_resize(size(px(910.0), px(700.0)));
    settle(visual);
}

fn selected_row_bounds(
    fixture: &Fixture,
    visual: &mut VisualTestContext,
) -> gpui::Bounds<gpui::Pixels> {
    let selected = fixture.game.borrow().selected();
    let row = row_of_node(fixture, visual, selected);
    let id = leak_id(format!("edit-notation-row-{row}"));
    visual.debug_bounds(id).expect("selected row bounds")
}

fn scroll_selected_mid_list(fixture: &Fixture, visual: &mut VisualTestContext, rows_above: usize) {
    let selected = fixture.game.borrow().selected();
    let row = row_of_node(fixture, visual, selected);
    fixture.view.update(visual, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: row.saturating_sub(rows_above),
            offset_in_item: px(0.0),
        });
        cx.notify();
    });
    settle(visual);
}

#[gpui::test]
async fn marking_and_commenting_keep_visible_selected_row_bounds(cx: &mut TestAppContext) {
    let pgn = cyclic_game(40);
    let (fixture, visual) = open(cx, &pgn);
    resize_to_window(visual);
    reload_path(&fixture, visual, &vec![0; 41]);
    scroll_selected_mid_list(&fixture, visual, 4);
    let before = selected_row_bounds(&fixture, visual);
    visual.simulate_keystrokes("1");
    settle(visual);
    assert_eq!(selected_row_bounds(&fixture, visual), before);
    visual.simulate_keystrokes("d");
    settle(visual);
    visual.simulate_input(" note");
    visual.simulate_keystrokes("ctrl-enter");
    settle(visual);
    assert_eq!(selected_row_bounds(&fixture, visual), before);
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
}

#[gpui::test]
async fn deleting_and_undoing_keep_the_selected_move_row_bounds(cx: &mut TestAppContext) {
    let pgn = cyclic_game(40);
    let (fixture, visual) = open(cx, &pgn);
    resize_to_window(visual);
    reload_path(&fixture, visual, &vec![0; 40]);
    scroll_selected_mid_list(&fixture, visual, 4);
    let selected = fixture.game.borrow().selected();
    let parent = fixture
        .game
        .borrow()
        .tree()
        .node(selected)
        .and_then(|node| node.parent())
        .expect("parent");
    visual.simulate_keystrokes("delete");
    settle(visual);
    assert_eq!(fixture.game.borrow().selected(), parent);
    let row = row_of_node(&fixture, visual, parent);
    assert_row_inside_list(
        visual,
        leak_id(format!("edit-notation-row-{row}")),
        "after delete",
    );
    visual.simulate_keystrokes("ctrl-z");
    settle(visual);
    assert_eq!(fixture.game.borrow().selected(), selected);
    let row = row_of_node(&fixture, visual, selected);
    assert_row_inside_list(
        visual,
        leak_id(format!("edit-notation-row-{row}")),
        "after undo",
    );
}

#[gpui::test]
async fn playing_a_move_reveals_the_new_selected_row(cx: &mut TestAppContext) {
    let pgn = cyclic_game(40);
    let (fixture, visual) = open(cx, &pgn);
    resize_to_window(visual);
    reload_path(&fixture, visual, &vec![0; 40]);
    let selected = fixture.game.borrow().selected();
    let row = row_of_node(&fixture, visual, selected);
    let list = visual.debug_bounds("edit-notation-list-box").expect("list");
    let visible = (f32::from(list.size.height) / 28.0).floor() as usize;
    fixture.view.update(visual, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: row.saturating_sub(visible.saturating_sub(1)),
            offset_in_item: px(0.0),
        });
        cx.notify();
    });
    settle(visual);
    play_squares(visual, "e2", "e4");
    settle(visual);
    let new_selected = fixture.game.borrow().selected();
    assert_ne!(new_selected, selected);
    let new_row = row_of_node(&fixture, visual, new_selected);
    let id = leak_id(format!("edit-notation-row-{new_row}"));
    assert_row_inside_list(visual, id, "played move");
}

#[gpui::test]
async fn collapsing_a_variation_keeps_visible_selected_row_bounds(cx: &mut TestAppContext) {
    let pgn = cyclic_game(30).replacen("5. Nf3 Nf6 ", "5. Nf3 Nf6 (5... d5 6. d4) ", 1);
    let (fixture, visual) = open(cx, &pgn);
    resize_to_window(visual);
    reload_path(&fixture, visual, &[0; 10]);
    scroll_selected_mid_list(&fixture, visual, 2);
    let before = selected_row_bounds(&fixture, visual);
    let d5 = node_named(&fixture.game.borrow(), "d5");
    let toggle = leak_id(format!("edit-variation-toggle-{d5}"));
    let bounds = visual.debug_bounds(toggle).expect("variation toggle");
    visual.simulate_click(bounds.center(), Modifiers::none());
    settle(visual);
    assert_eq!(selected_row_bounds(&fixture, visual), before);
}

fn missing_access() -> GameAccess {
    GameAccess::new(|_| None, |_, _| None)
}

#[gpui::test]
async fn missing_tab_renders_empty_state_and_handles_noops(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let (view, visual) = cx.add_window_view(move |_, cx| EditGameView::new(missing_access(), cx));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    draw(visual);
    assert!(visual.debug_bounds("edit-game-empty").is_some());
    assert!(view.read_with(visual, |view, _| view.snapshot().is_none()));
    let mv = "e2e4"
        .parse::<shakmaty::uci::UciMove>()
        .expect("uci")
        .to_move(&shakmaty::Chess::new())
        .expect("legal");
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.handle_intent(&Intent::Move(mv), window, cx);
            view.handle_intent(
                &Intent::DrawCircle {
                    square: Square::E4,
                    color: ShapeColor::Green,
                },
                window,
                cx,
            );
            view.handle_intent(
                &Intent::DrawArrow {
                    from: Square::E2,
                    to: Square::E4,
                    color: ShapeColor::Green,
                },
                window,
                cx,
            );
            let _ = view.focus_handle(cx);
            view.reload(cx);
            view.update_game(cx, |_| {});
            view.update_result(cx, |_| Ok(()));
            view.toggle_collapsed(NodeId::root(), cx);
            view.start_comment(window, cx);
            view.cancel_comment(window, cx);
            view.apply_comment(window, cx);
            view.finish_comment(cx);
            view.apply_pending_scroll(PendingScroll::None, cx);
            view.apply_pending_scroll(PendingScroll::Keep(px(0.0)), cx);
            view.reveal_selected();
            let _ = view.render_game(window, cx);
        });
    });
}

struct DummyEvalBar;

impl Render for DummyEvalBar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
            .debug_selector(|| "eval-bar".to_owned())
            .size(px(40.0))
    }
}

#[gpui::test]
async fn eval_bar_is_placed_beside_the_board(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_some())
    );
    fixture.view.update(visual, |view, cx| {
        let bar = cx.new(|_| DummyEvalBar);
        view.set_eval_bar(bar.into(), cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("eval-bar").is_some());
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    let column = visual
        .debug_bounds("edit-game-board-column")
        .expect("board column");
    assert_eq!(
        column.size.width - board.size.width,
        px(48.0),
        "the eval bar must widen the board column"
    );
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

#[gpui::test]
async fn detached_selection_renders_and_comment_guard_returns(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let mut game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    let root = game.tree().root();
    let child = game
        .tree()
        .children(root)
        .and_then(|items| items.first().copied())
        .expect("child");
    game.delete(child).expect("delete");
    let mut snapshot = GameSnapshot::capture(&game);
    snapshot.selected = child;
    let state = Rc::new(RefCell::new(snapshot));
    let (view, visual) = cx.add_window_view(move |_, cx| {
        EditGameView::new(snapshot_state_access(Rc::clone(&state)), cx)
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    draw(visual);
    assert_eq!(
        view.read_with(visual, |view, _| view.snapshot().map(|item| item.selected)),
        Some(child)
    );
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.start_comment(window, cx);
            view.handle_intent(
                &Intent::DrawCircle {
                    square: Square::E4,
                    color: ShapeColor::Green,
                },
                window,
                cx,
            );
        });
    });
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
}

#[gpui::test]
async fn reveal_selected_stops_when_the_selected_node_is_gone(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let mut game = EditedGame::from_tree(parse_game("1. e4 e5 *").tree);
    let root = game.tree().root();
    let e4 = game
        .tree()
        .children(root)
        .and_then(|items| items.first().copied())
        .expect("e4");
    let state = Rc::new(RefCell::new(GameSnapshot::capture(&game)));
    let access_state = Rc::clone(&state);
    let (view, visual) =
        cx.add_window_view(move |_, cx| EditGameView::new(snapshot_state_access(access_state), cx));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    game.delete(e4).expect("delete");
    let mut next = GameSnapshot::capture(&game);
    next.selected = e4;
    {
        let mut guard = state.borrow_mut();
        *guard = next;
    }
    view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
}

#[gpui::test]
async fn root_selection_opens_no_comment(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.start_comment(window, cx));
    });
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
}

#[gpui::test]
async fn captured_material_and_positive_advantage_are_shown(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 d5 2. exd5 *");
    reload_path(&fixture, visual, &[0, 0, 0]);
    draw(visual);
    let tree = a11y_tree(visual);
    let text = serde_json::to_string(&tree).unwrap_or_default();
    assert!(text.contains("Captured pieces"), "{text}");
    assert_eq!(text.matches("edit-material-captured").count(), 1, "{text}");
}

#[gpui::test]
async fn start_position_shows_no_empty_captured_material_strokes(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, "1. e4 *");
    draw(visual);
    let text = serde_json::to_string(&a11y_tree(visual)).unwrap_or_default();
    assert!(!text.contains("Captured pieces"), "{text}");
    assert!(!text.contains("edit-material-captured"), "{text}");
}

#[gpui::test]
async fn context_menu_keyboard_wraps_activates_and_ignores_unknown_keys(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e4_row = row_of_node(&fixture, visual, e4);
    select_via_reload(&fixture, visual, e4);
    click_row(visual, e4_row);
    visual.simulate_keystrokes("shift-f10");
    visual.simulate_keystrokes("a");
    assert!(visual.debug_bounds("edit-context-menu").is_some());
    // Going up from the first entry wraps to the last ones.
    visual.simulate_keystrokes("up up up up up");
    visual.simulate_keystrokes("space");
    assert!(visual.debug_bounds("edit-context-menu").is_none());
    assert!(glyph_present(&fixture, e4, 4));
}

#[gpui::test]
async fn the_move_menu_stays_inside_the_window_wherever_it_opens(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let window = visual.update(|window, _| window.bounds().size);
    for corner in [
        point(px(10.0), px(10.0)),
        point(window.width - px(4.0), window.height - px(4.0)),
    ] {
        fixture.view.update_in(visual, |view, window, cx| {
            let request = ContextMenuRequest {
                node: view.snapshot.as_ref().expect("game").selected,
                at: corner,
            };
            view.open_context_menu(request, window, cx);
        });
        draw(visual);
        let menu = visual.debug_bounds("edit-context-menu").expect("menu");
        assert!(menu.top() >= px(0.0) && menu.left() >= px(0.0), "{menu:?}");
        assert!(menu.bottom() <= window.height, "{menu:?} in {window:?}");
        assert!(menu.right() <= window.width, "{menu:?} in {window:?}");
    }
}

#[gpui::test]
async fn context_menu_mouse_promotes_comments_and_closes_outside(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let c5 = node_named(&fixture.game.borrow(), "c5");
    let c5_row = row_of_node(&fixture, visual, c5);
    right_click_row(visual, c5_row);
    let promote = menu_item_center(visual, "edit-menu-promote");
    visual.simulate_click(promote, Modifiers::none());
    let parent = fixture
        .game
        .borrow()
        .tree()
        .node(c5)
        .and_then(|node| node.parent())
        .expect("parent");
    assert_eq!(
        fixture
            .game
            .borrow()
            .tree()
            .children(parent)
            .and_then(|items| items.first().copied()),
        Some(c5)
    );
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e4_row = row_of_node(&fixture, visual, e4);
    right_click_row(visual, e4_row);
    let comment = menu_item_center(visual, "edit-menu-comment");
    visual.simulate_click(comment, Modifiers::none());
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_keystrokes("escape");
    let root = visual.debug_bounds("edit-game-view").expect("root");
    let outside = point(root.origin.x + px(4.0), root.origin.y + px(4.0));
    right_click_row(visual, e4_row);
    visual.simulate_click(outside, Modifiers::none());
    assert!(visual.debug_bounds("edit-context-menu").is_none());
    right_click_row(visual, e4_row);
    visual.simulate_mouse_down(outside, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(outside, MouseButton::Right, Modifiers::none());
    assert!(visual.debug_bounds("edit-context-menu").is_none());
}

#[gpui::test]
async fn unhandled_and_modified_keys_leave_the_game_untouched(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let before = fixture.game.borrow().selected();
    visual.simulate_keystrokes("ctrl-x");
    visual.simulate_keystrokes("alt-f");
    visual.simulate_keystrokes("f10");
    assert_eq!(fixture.game.borrow().selected(), before);
    assert_eq!(fixture.game.borrow().orientation(), Orientation::White);
}

#[gpui::test]
async fn missing_selection_ignores_edit_commands(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let (view, visual) = cx.add_window_view(move |_, cx| EditGameView::new(missing_access(), cx));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.execute_command(CommandId::Delete, window, cx);
            view.execute_command(CommandId::Glyph1, window, cx);
        });
    });
}

#[gpui::test]
async fn out_of_range_row_renders_empty_element(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    fixture.view.update(visual, |view, cx| {
        let _ = view.render_notation_item(9999, cx);
    });
}

#[gpui::test]
async fn glyph_on_an_unselected_move_uses_the_accent_colour(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let e4 = node_named(&fixture.game.borrow(), "e4");
    select_via_reload(&fixture, visual, e4);
    visual.simulate_keystrokes("1");
    visual.simulate_keystrokes("right");
    draw(visual);
    let tree = a11y_tree(visual);
    let text = serde_json::to_string(&tree).unwrap_or_default();
    assert!(text.contains("e4 !!"), "{text}");
}

#[gpui::test]
async fn premove_and_engine_shape_intents_are_ignored(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let before = fixture.game.borrow().revision();
    let premove = Premove::new(Square::E2, Square::E4, None);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.handle_intent(&Intent::QueuePremove(premove), window, cx);
            view.handle_intent(
                &Intent::DrawCircle {
                    square: Square::D4,
                    color: ShapeColor::Engine,
                },
                window,
                cx,
            );
        });
    });
    assert_eq!(fixture.game.borrow().revision(), before);
}

#[gpui::test]
async fn variation_toggle_and_move_cell_respond_to_enter(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let c5 = node_named(&fixture.game.borrow(), "c5");
    let toggle_id = leak_id(format!("edit-variation-toggle-{c5}"));
    let toggle = visual.debug_bounds(toggle_id).expect("variation toggle");
    visual.simulate_click(toggle.center(), Modifiers::none());
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.collapsed.contains(&c5))
    );
    visual.simulate_keystrokes("enter");
    assert!(
        !fixture
            .view
            .read_with(visual, |view, _| view.collapsed.contains(&c5))
    );
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e5 = node_named(&fixture.game.borrow(), "e5");
    let cell = leak_id(format!("edit-move-{e4}"));
    let bounds = visual.debug_bounds(cell).expect("move cell");
    visual.simulate_click(bounds.center(), Modifiers::none());
    assert_eq!(fixture.game.borrow().selected(), e4);
    for _ in 0..40 {
        visual.update(|window, cx| window.focus_next(cx));
        let on_cell = visual.update(|window, _| {
            window.context_stack().iter().any(|context| {
                context
                    .primary()
                    .is_some_and(|primary| primary.key.as_ref() == "edit_move")
            })
        });
        if on_cell {
            break;
        }
    }
    visual.simulate_keystrokes("right");
    assert_eq!(fixture.game.borrow().selected(), e5);
    visual.simulate_keystrokes("space");
    assert_eq!(fixture.game.borrow().selected(), e4);
}

fn selected_comments(fixture: &Fixture, node: NodeId) -> Vec<String> {
    comments_of(fixture, node)
}

fn open_comment_with_text(visual: &mut VisualTestContext, text: &str) {
    visual.simulate_keystrokes("d");
    visual.simulate_input(text);
}

#[gpui::test]
async fn comment_escape_cancels_and_ctrl_enter_applies_as_one_undo_step(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    let before = fixture.game.borrow().revision();
    open_comment_with_text(visual, " and more");
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_keystrokes("escape");
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    assert_eq!(fixture.game.borrow().revision(), before);
    open_comment_with_text(visual, " added");
    visual.simulate_keystrokes("ctrl-enter");
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    let comments = selected_comments(&fixture, selected);
    assert!(
        comments.iter().any(|text| text.contains("King pawn added")),
        "{comments:?}"
    );
    assert_ne!(fixture.game.borrow().revision(), before);
    visual.simulate_keystrokes("ctrl-z");
    assert_eq!(
        selected_comments(&fixture, selected),
        vec!["King pawn".to_owned()]
    );
}

fn focus_is_on_comment(fixture: &Fixture, visual: &mut VisualTestContext) -> bool {
    visual.update(|window, cx| {
        fixture
            .view
            .read(cx)
            .comment
            .as_ref()
            .is_some_and(|edit| edit.input.read(cx).focus_handle(cx).is_focused(window))
    })
}

#[gpui::test]
async fn comment_blur_applies_and_keys_do_not_change_selection_inside_field(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    visual.simulate_keystrokes("right");
    let second = fixture.game.borrow().selected();
    open_comment_with_text(visual, " x");
    assert!(focus_is_on_comment(&fixture, visual));
    visual.simulate_keystrokes("left");
    assert_eq!(fixture.game.borrow().selected(), second);
    draw(visual);
    click_square(visual, BoardOrientation::WhiteBottom, "d4");
    draw(visual);
    visual.run_until_parked();
    draw(visual);
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    let comments = selected_comments(&fixture, second);
    assert!(
        comments.iter().any(|text| text.contains('x')),
        "{comments:?}"
    );
}

fn comment_hint_tree(cx: &mut TestAppContext) -> String {
    let (_fixture, visual) = open(cx, "1. e4 *");
    visual.simulate_keystrokes("right d");
    draw(visual);
    serde_json::to_string(&a11y_tree(visual)).unwrap_or_default()
}

#[gpui::test]
async fn comment_hint_uses_ctrl_on_linux_and_cmd_on_mac(cx: &mut TestAppContext) {
    let english = comment_hint_tree(cx);
    assert!(english.contains("Ctrl+Enter saves"), "{english}");
    assert!(!english.contains("Ctrl/Cmd"), "{english}");
}

#[gpui::test]
async fn comment_hint_uses_cmd_on_mac(cx: &mut TestAppContext) {
    cx.set_platform_info(gpui::PlatformInfo {
        os: gpui::OperatingSystem::Mac,
        target: gpui::PlatformTarget::Native,
    });
    let tree = comment_hint_tree(cx);
    assert!(tree.contains("Cmd+Enter saves"), "{tree}");
}

#[gpui::test]
async fn comment_hint_translates_the_secondary_modifier(cx: &mut TestAppContext) {
    cx.update(|cx| Language::German.apply(cx));
    let tree = comment_hint_tree(cx);
    assert!(tree.contains("Strg+Enter speichert"), "{tree}");
}

#[gpui::test]
async fn unchanged_comment_does_not_edit_the_game(cx: &mut TestAppContext) {
    let pgn = "1. e4 {first comment} {second comment} e5 {text before [%clk 0:01:00]} *";
    let (fixture, visual) = open(cx, pgn);
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e5 = node_named(&fixture.game.borrow(), "e5");
    let before = fixture.game.borrow().revision();
    select_via_reload(&fixture, visual, e4);
    let e4_row = row_of_node(&fixture, visual, e4);
    click_row(visual, e4_row);
    let original = comments_of(&fixture, e4);
    open_comment_with_text(visual, "");
    visual.simulate_keystrokes("ctrl-enter");
    assert_eq!(fixture.game.borrow().revision(), before);
    assert!(!fixture.game.borrow().is_unsaved());
    assert_eq!(comments_of(&fixture, e4), original);
    let e5_row = row_of_node(&fixture, visual, e5);
    click_row(visual, e5_row);
    let original_e5 = comments_of(&fixture, e5);
    open_comment_with_text(visual, "");
    visual.simulate_keystrokes("ctrl-enter");
    assert_eq!(fixture.game.borrow().revision(), before);
    assert_eq!(comments_of(&fixture, e5), original_e5);
}

#[gpui::test]
async fn unchanged_comment_normalised_by_the_input_does_not_edit_the_game(cx: &mut TestAppContext) {
    let mut game = EditedGame::from_tree(parse_game("1. e4 e5 2. Nf3 *").tree);
    let cases = [
        ("e4", "Tab\there"),
        ("e5", "First\r\nSecond"),
        ("Nf3", "Trailing blank line\n\n"),
    ];
    for (san, raw) in cases {
        let node = node_named(&game, san);
        drop(game.apply(Edit::SetComment {
            node,
            text: raw.to_owned(),
        }));
    }
    let before = game.revision();
    let unsaved_before = game.is_unsaved();
    let (fixture, visual) = open_edited(cx, game);
    for (san, raw) in cases {
        let node = node_named(&fixture.game.borrow(), san);
        select_via_reload(&fixture, visual, node);
        let row = row_of_node(&fixture, visual, node);
        click_row(visual, row);
        open_comment_with_text(visual, "");
        visual.simulate_keystrokes("ctrl-enter");
        assert_eq!(fixture.game.borrow().revision(), before, "{san}");
        assert_eq!(comments_of(&fixture, node), vec![raw.to_owned()], "{san}");
        assert_eq!(fixture.game.borrow().is_unsaved(), unsaved_before, "{san}");
    }
}

#[gpui::test]
async fn finish_comment_applies_pending_text_without_focus_and_for_its_own_node(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let e4 = fixture.game.borrow().selected();
    open_comment_with_text(visual, " pending");
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    fixture
        .view
        .update(visual, |view, cx| view.finish_comment(cx));
    let comments = selected_comments(&fixture, e4);
    assert!(
        comments.iter().any(|text| text.contains("pending")),
        "{comments:?}"
    );
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    focus_board(visual);
    visual.simulate_keystrokes("right");
    let e5 = fixture.game.borrow().selected();
    assert_eq!(e5, node_named(&fixture.game.borrow(), "e5"));
    open_comment_with_text(visual, " second");
    select_via_reload(&fixture, visual, e4);
    fixture
        .view
        .update(visual, |view, cx| view.finish_comment(cx));
    let comments = selected_comments(&fixture, e5);
    assert!(
        comments.iter().any(|text| text.contains("second")),
        "{comments:?}"
    );
}

#[gpui::test]
async fn finish_comment_after_node_removal_closes_without_panicking(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let e4 = fixture.game.borrow().selected();
    open_comment_with_text(visual, " lost");
    drop(fixture.game.borrow_mut().apply(Edit::Delete(e4)));
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
    fixture
        .view
        .update(visual, |view, cx| view.finish_comment(cx));
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    assert!(fixture.game.borrow().tree().node(e4).is_none());
}

#[gpui::test]
async fn long_comment_is_one_row_with_all_text(cx: &mut TestAppContext) {
    let text = "This is a long comment that would previously be split at fifty-six characters and cut off with an ellipsis when the panel is narrow, and now it must stay available as one wrapping row.";
    let pgn = format!("1. e4 {{{text}}} e5 *");
    let (fixture, visual) = open(cx, &pgn);
    let rows = fixture.view.read_with(visual, |view, _| view.rows.clone());
    let comments: Vec<_> = rows
        .iter()
        .filter(|row| matches!(row.kind, RowKind::Comment(_)))
        .collect();
    assert_eq!(comments.len(), 1);
    let RowKind::Comment(body) = &comments[0].kind else {
        panic!("comment row");
    };
    assert_eq!(body, text);
}

#[gpui::test]
async fn comment_wraps_to_the_real_panel_width_without_cutting_text(cx: &mut TestAppContext) {
    let text = "A comment with enough words to wrap over several lines in a narrow panel and never be cut off with an ellipsis anywhere in the text.";
    let pgn = format!("1. e4 {{{text}}} e5 *");
    let (fixture, visual) = open(cx, &pgn);
    visual.simulate_resize(size(px(360.0), px(800.0)));
    visual.run_until_parked();
    draw(visual);
    let comment_row = fixture
        .view
        .read_with(visual, |view, _| {
            view.rows
                .iter()
                .position(|row| matches!(row.kind, RowKind::Comment(_)))
        })
        .expect("comment row");
    let bounds = fixture
        .view
        .read_with(visual, |view, _| {
            view.list_state.bounds_for_item(comment_row)
        })
        .expect("comment bounds");
    assert!(f32::from(bounds.size.height) > 28.0);
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree");
    assert!(tree.contains(text), "comment text is not accessible");
}

fn long_game_with_huge_comment(moves: usize) -> EditedGame {
    let mut tree = GameTree::new(StartPosition::standard());
    let mut parent = tree.root();
    for _ in 0..moves {
        let Ok(child) = tree.add_step(parent, Step::Null) else {
            break;
        };
        parent = child;
    }
    let mut game = EditedGame::from_tree(tree);
    let comment = "lorem ipsum dolor sit amet ".repeat(4000);
    drop(game.apply(Edit::SetComment {
        node: parent,
        text: comment,
    }));
    game
}

#[gpui::test]
async fn very_long_game_and_huge_comment_stay_virtualised_and_reachable(cx: &mut TestAppContext) {
    let game = long_game_with_huge_comment(20_000);
    let (fixture, visual) = open_edited(cx, game);
    let (rows, comment_row) = fixture.view.read_with(visual, |view, _| {
        (
            view.rows.len(),
            view.rows
                .iter()
                .position(|row| matches!(row.kind, RowKind::Comment(_))),
        )
    });
    assert_eq!(rows, 10_002);
    assert!(comment_row.is_some());
    focus_board(visual);
    visual.simulate_keystrokes("end");
    visual.run_until_parked();
    draw(visual);
    let last_row = fixture.view.read_with(visual, |view, _| view.rows.len());
    assert_eq!(last_row, 10_002);
    if let Some(index) = comment_row {
        fixture.view.update(visual, |view, cx| {
            view.list_state.scroll_to(gpui::ListOffset {
                item_ix: index,
                offset_in_item: px(0.0),
            });
            cx.notify();
        });
        for _ in 0..4 {
            visual.run_until_parked();
            draw(visual);
        }
        let info = fixture.view.read_with(visual, |view, _| {
            (
                view.list_state.logical_scroll_top().item_ix,
                view.list_state.item_count(),
                view.list_state.bounds_for_item(index),
            )
        });
        assert!(info.2.is_some(), "index {index} info {info:?}");
    }
}

struct SizedParent {
    edit: Entity<EditGameView>,
    width: f32,
    height: f32,
}

impl Render for SizedParent {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div().size_full().child(
            gpui::div()
                .w(px(self.width))
                .h(px(self.height))
                .child(self.edit.clone()),
        )
    }
}

#[gpui::test]
async fn layout_follows_the_view_bounds_not_the_window(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let game = Rc::new(RefCell::new(EditedGame::from_tree(parse_game(GAME).tree)));
    let access = test_access(game);
    let (root, visual) = cx.add_window_view(move |_, cx| {
        let edit = cx.new(|cx| EditGameView::new(access, cx));
        SizedParent {
            edit,
            width: 420.0,
            height: 520.0,
        }
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    draw(visual);
    visual.run_until_parked();
    draw(visual);
    let board = visual.debug_bounds("enter-move-hit").expect("board bounds");
    assert!(f32::from(board.size.width) <= 420.0);
    assert!(f32::from(board.size.height) <= 520.0);
    root.update(visual, |parent, cx| {
        parent.width = 300.0;
        cx.notify();
    });
    visual.run_until_parked();
    draw(visual);
    visual.run_until_parked();
    draw(visual);
    let board = visual
        .debug_bounds("enter-move-hit")
        .expect("board bounds after resize");
    assert!(f32::from(board.size.width) <= 300.0);
}

#[gpui::test]
async fn lower_player_sits_directly_under_the_board(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    let player = visual
        .debug_bounds("edit-player-white")
        .expect("bottom player");
    let gap = f32::from(player.origin.y - (board.origin.y + board.size.height));
    assert!(
        (0.0..=16.0).contains(&gap),
        "gap between board and player: {gap}"
    );
    let before = board.size;
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert!(visual.debug_bounds("enter-move-entry").is_some());
    assert_eq!(
        visual.debug_bounds("enter-move-hit").expect("board").size,
        before
    );
    let _ = fixture.game.borrow();
}

#[gpui::test]
async fn rejected_edit_shows_message_and_can_be_dismissed(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let e4 = fixture.game.borrow().selected();
    open_comment_with_text(visual, " lost");
    drop(fixture.game.borrow_mut().apply(Edit::Delete(e4)));
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
    fixture
        .view
        .update(visual, |view, cx| view.finish_comment(cx));
    visual.run_until_parked();
    assert!(visual.debug_bounds("edit-error").is_some());
    let tree = a11y_tree(visual);
    let text = serde_json::to_string(&tree).unwrap_or_default();
    assert!(
        text.contains("The move is no longer in the game."),
        "{text}"
    );
    let dismiss = visual.debug_bounds("edit-error-dismiss").expect("dismiss");
    visual.simulate_click(dismiss.center(), Modifiers::none());
    assert!(visual.debug_bounds("edit-error").is_none());
}

fn reload_path(fixture: &Fixture, visual: &mut VisualTestContext, path: &[usize]) {
    fixture.game.borrow_mut().go_to_path(path);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
}

#[gpui::test]
async fn default_keys_match_the_old_app_for_branch_navigation(cx: &mut TestAppContext) {
    let pgn = "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 (2... d6) *";
    let (fixture, visual) = open(cx, pgn);
    visual.simulate_keystrokes("shift-right");
    assert_eq!(select_path(&fixture), vec![0]);
    visual.simulate_keystrokes("shift-right");
    assert_eq!(select_path(&fixture), vec![0, 0, 0]);
    visual.simulate_keystrokes("shift-right");
    assert_eq!(select_path(&fixture), vec![0, 0, 0, 0]);
    reload_path(&fixture, visual, &[0, 0, 0]);
    visual.simulate_keystrokes("shift-left");
    assert_eq!(select_path(&fixture), vec![0]);
    visual.simulate_keystrokes("shift-left");
    assert_eq!(select_path(&fixture), Vec::<usize>::new());
}

#[gpui::test]
async fn default_keys_start_and_end_the_game_and_variation(cx: &mut TestAppContext) {
    let pgn = "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 (2... d6) *";
    let (fixture, visual) = open(cx, pgn);
    visual.simulate_keystrokes("shift-down");
    assert_eq!(select_path(&fixture), vec![0, 0, 0, 0]);
    visual.simulate_keystrokes("shift-up");
    assert_eq!(select_path(&fixture), Vec::<usize>::new());
    visual.simulate_keystrokes("end");
    assert_eq!(select_path(&fixture), vec![0, 0, 0, 0]);
    visual.simulate_keystrokes("home");
    assert_eq!(select_path(&fixture), Vec::<usize>::new());
    reload_path(&fixture, visual, &[0, 1, 0]);
    visual.simulate_keystrokes("up");
    assert_eq!(select_path(&fixture), vec![0, 1]);
    visual.simulate_keystrokes("down");
    assert_eq!(select_path(&fixture), vec![0, 1, 0]);
}

#[gpui::test]
async fn default_keys_cycle_variations_with_c_and_x(cx: &mut TestAppContext) {
    let pgn = "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 (2... d6) *";
    let (fixture, visual) = open(cx, pgn);
    reload_path(&fixture, visual, &[0, 0]);
    visual.simulate_keystrokes("c");
    assert_eq!(select_path(&fixture), vec![0, 1]);
    visual.simulate_keystrokes("x");
    assert_eq!(select_path(&fixture), vec![0, 0]);
    visual.simulate_keystrokes("x");
    assert_eq!(select_path(&fixture), vec![0, 1]);
    visual.simulate_keystrokes("c");
    assert_eq!(select_path(&fixture), vec![0, 0]);
}

fn variation_toggle_point(
    visual: &mut VisualTestContext,
    fixture: &Fixture,
    c5: NodeId,
) -> gpui::Point<gpui::Pixels> {
    let toggle_row = fixture
        .view
        .read_with(visual, |view, _| {
            view.rows
                .iter()
                .position(|row| row.node == Some(c5) && matches!(row.kind, RowKind::VariationStart))
        })
        .expect("toggle row");
    let bounds = visual
        .debug_bounds("edit-notation-list-box")
        .expect("list bounds");
    point(
        bounds.origin.x + px(8.0 + 16.0 + 11.0),
        bounds.origin.y + px(toggle_row as f32 * 28.0 + 14.0),
    )
}

fn row_nodes(fixture: &Fixture, visual: &mut VisualTestContext) -> Vec<Option<NodeId>> {
    fixture.view.read_with(visual, |view, _| {
        view.rows.iter().map(|row| row.node).collect()
    })
}

#[gpui::test]
async fn collapsing_a_variation_hides_children_and_navigation_expands_it(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let c5 = node_named(&fixture.game.borrow(), "c5");
    let variation_child = fixture
        .game
        .borrow()
        .tree()
        .children(c5)
        .and_then(|children| children.first().copied())
        .expect("variation child");
    let toggle = variation_toggle_point(visual, &fixture, c5);
    visual.simulate_click(toggle, Modifiers::none());
    let rows = row_nodes(&fixture, visual);
    assert!(!rows.contains(&Some(variation_child)));
    assert!(
        !fixture
            .view
            .read_with(visual, |view, _| view.row_index.contains_key(&c5))
    );
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e4_row = row_of_node(&fixture, visual, e4);
    click_row(visual, e4_row);
    visual.simulate_keystrokes("right");
    visual.simulate_keystrokes("c");
    assert_eq!(fixture.game.borrow().selected(), c5);
    let rows = row_nodes(&fixture, visual);
    assert!(rows.contains(&Some(c5)));
    assert!(rows.contains(&Some(variation_child)));
    assert!(
        !fixture
            .view
            .read_with(visual, |view, _| view.collapsed.contains(&c5))
    );
    let result_rows = fixture.view.read_with(visual, |view, _| {
        view.rows
            .iter()
            .filter(|row| matches!(row.kind, RowKind::Result(_)))
            .count()
    });
    assert_eq!(result_rows, 1);
}

fn board_typed(fixture: &Fixture, visual: &mut VisualTestContext) -> String {
    fixture.view.read_with(visual, |view, cx| {
        view.board.read(cx).machine().typed().to_owned()
    })
}

fn board_cursor_mode(fixture: &Fixture, visual: &mut VisualTestContext) -> bool {
    fixture.view.read_with(visual, |view, cx| {
        view.board.read(cx).machine().cursor_mode()
    })
}

#[gpui::test]
async fn board_cursor_mode_owns_all_plain_keys(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    visual.simulate_keystrokes("space");
    assert!(board_cursor_mode(&fixture, visual));
    visual.simulate_input("Kb6");
    visual.simulate_input("c5");
    visual.simulate_input("f3");
    assert_eq!(board_typed(&fixture, visual), "Kb6c5f3");
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    assert_eq!(fixture.game.borrow().orientation(), Orientation::White);
    assert!(!glyph_present(&fixture, selected, 4));
    assert!(board_cursor_mode(&fixture, visual));
}

#[gpui::test]
async fn outside_cursor_letters_are_ignored_and_commands_run(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    visual.simulate_input("Kb");
    assert_eq!(board_typed(&fixture, visual), "");
    assert!(!board_cursor_mode(&fixture, visual));
    visual.simulate_keystrokes("6");
    assert!(glyph_present(&fixture, selected, 4));
    visual.simulate_keystrokes("d");
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_keystrokes("escape");
    visual.simulate_keystrokes("f");
    assert_eq!(fixture.game.borrow().orientation(), Orientation::Black);
}

#[gpui::test]
async fn the_keys_of_the_game_work_beside_the_explorer(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("b right");
    assert!(visual.debug_bounds("edit-explorer-panel").is_some());
    let selected = fixture.game.borrow().selected();
    assert_ne!(selected, fixture.game.borrow().tree().root());
    // The move list is hidden, so the edit has nothing to scroll.
    visual.simulate_keystrokes("4");
    assert!(glyph_present(&fixture, selected, 6));
    assert!(visual.debug_bounds("edit-explorer-panel").is_some());
    visual.simulate_keystrokes("d");
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_keystrokes("escape b shift-f10");
    assert!(visual.debug_bounds("edit-notation-panel").is_some());
    assert!(visual.debug_bounds("edit-context-menu").is_some());
}

fn command_enabled(fixture: &Fixture, visual: &mut VisualTestContext, id: CommandId) -> bool {
    fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English))
        .into_iter()
        .find(|command| command.id == id)
        .is_some_and(|command| command.enabled)
}

fn a11y_tree(visual: &mut VisualTestContext) -> serde_json::Value {
    visual.update(|window, _| window.refresh());
    let text = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree");
    serde_json::from_str(&text).expect("json tree")
}

fn button_aria(visual: &mut VisualTestContext, label: &str) -> Option<(String, Option<String>)> {
    let tree = a11y_tree(visual);
    let nodes = tree.get("nodes").and_then(|value| value.as_object())?;
    for node in nodes.values() {
        let aria = node.get("aria")?;
        if aria.get("label").and_then(|value| value.as_str()) == Some(label) {
            let role = aria
                .get("role")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned();
            let description = aria
                .get("description")
                .and_then(|value| value.as_str())
                .map(str::to_owned);
            return Some((role, description));
        }
    }
    None
}

fn click_toolbar(visual: &mut VisualTestContext, id: &'static str) {
    let button = visual.debug_bounds(id).expect("toolbar button");
    visual.simulate_click(button.center(), Modifiers::none());
}

fn assert_history_state(fixture: &Fixture, visual: &mut VisualTestContext, undo: bool, redo: bool) {
    assert_eq!(command_enabled(fixture, visual, CommandId::Undo), undo);
    assert_eq!(command_enabled(fixture, visual, CommandId::Redo), redo);
}

fn assert_undo_disabled(visual: &mut VisualTestContext, disabled: bool) {
    let expected = if disabled {
        Some(("Button".to_owned(), Some("Disabled".to_owned())))
    } else {
        Some(("Button".to_owned(), None))
    };
    assert_eq!(button_aria(visual, "Undo"), expected);
}

#[gpui::test]
async fn undo_redo_commands_and_disabled_toolbar_buttons_follow_history(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    assert_history_state(&fixture, visual, false, false);
    assert_undo_disabled(visual, true);
    click_toolbar(visual, "edit-toolbar-undo");
    assert_eq!(select_path(&fixture), Vec::<usize>::new());
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    visual.simulate_keystrokes("1");
    assert_history_state(&fixture, visual, true, false);
    click_toolbar(visual, "edit-toolbar-undo");
    assert!(!glyph_present(&fixture, selected, 3));
    assert_history_state(&fixture, visual, false, true);
    assert_undo_disabled(visual, true);
    click_toolbar(visual, "edit-toolbar-redo");
    assert!(glyph_present(&fixture, selected, 3));
    fixture.game.borrow_mut().undo();
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
    assert_history_state(&fixture, visual, false, true);
    drop(fixture.game.borrow_mut().apply(Edit::ToggleGlyph {
        node: selected,
        glyph: Glyph(1),
    }));
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.run_until_parked();
    assert_history_state(&fixture, visual, true, false);
}

#[gpui::test]
async fn the_buttons_below_the_moves_step_through_the_game(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 e5 2. Nf3 *");
    for (button, path) in [
        ("edit-toolbar-next", vec![0]),
        ("edit-toolbar-end", vec![0, 0, 0]),
        ("edit-toolbar-previous", vec![0, 0]),
        ("edit-toolbar-start", vec![]),
    ] {
        click_toolbar(visual, button);
        assert_eq!(select_path(&fixture), path, "{button}");
    }
}

#[gpui::test]
async fn disabled_commands_and_missing_tab_are_handled(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    for id in [
        CommandId::Previous,
        CommandId::Delete,
        CommandId::Comment,
        CommandId::Promote,
    ] {
        let entry = commands
            .iter()
            .find(|command| command.id == id)
            .expect("command");
        assert!(!entry.enabled, "{id:?} disabled at root");
    }
    visual.simulate_keystrokes("delete");
    let root = fixture.game.borrow().tree().root();
    let children = fixture
        .game
        .borrow()
        .tree()
        .children(root)
        .map(<[NodeId]>::len);
    assert_eq!(children, Some(0));
    let label = crate::translate_text::translate(Language::German, "edit.view.label");
    assert_eq!(label, "Partie-Editor");
}

#[test]
fn snapshot_position_and_last_move_follow_selection_and_fallbacks() {
    let mut game = EditedGame::from_tree(parse_game("1. e4 e5 *").tree);
    game.go_to_path(&[0]);
    let snapshot = GameSnapshot::capture(&game);
    assert_eq!(snapshot.position(), game.position());
    assert_eq!(snapshot.last_move(), Some((Square::E2, Square::E4)));
    let mut detached = snapshot;
    let other = long_null_game(50);
    let mut leaf = other.tree().root();
    while let Some(child) = other
        .tree()
        .children(leaf)
        .and_then(|children| children.first().copied())
    {
        leaf = child;
    }
    detached.selected = leaf;
    assert_eq!(detached.position(), detached.tree.start().position());
    assert_eq!(detached.last_move(), None);
}

#[gpui::test]
async fn reload_clears_the_view_when_the_tab_disappears(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let game = EditedGame::from_tree(parse_game("1. e4 e5 *").tree);
    let state = Rc::new(RefCell::new(Some(GameSnapshot::capture(&game))));
    let reader = Rc::clone(&state);
    let access = GameAccess::new(move |_| reader.borrow().clone(), |_, _| None);
    let (view, visual) = cx.add_window_view(move |_, cx| EditGameView::new(access, cx));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    draw(visual);
    assert!(view.read_with(visual, |view, _| view.snapshot().is_some()));
    *state.borrow_mut() = None;
    view.update(visual, |view, cx| view.reload(cx));
    assert!(view.read_with(visual, |view, _| {
        view.snapshot().is_none()
            && view.rows.is_empty()
            && view.row_index.is_empty()
            && view.rows_version.is_none()
            && view.comment.is_none()
            && view.context_menu.is_none()
            && view.edit_error.is_none()
    }));
}

#[gpui::test]
async fn content_and_position_changes_emit_only_their_events(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 e5 *");
    fixture.events.borrow_mut().clear();
    fixture.view.update(visual, |view, cx| {
        view.update_game(cx, |game| {
            game.apply(kingfisher_domain::edit_tree::Edit::SetTag {
                name: "White".into(),
                value: "Alice".into(),
            })
            .expect("tag");
        });
    });
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[EditGameEvent::ContentChanged]
    );
    fixture.events.borrow_mut().clear();
    fixture.view.update(visual, |view, cx| {
        view.update_game(cx, |game| {
            assert!(game.next_move());
        });
    });
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[
            EditGameEvent::PositionChanged,
            EditGameEvent::MovePlayed {
                san: "e4".to_owned()
            },
        ]
    );
}

#[gpui::test]
async fn sync_scroll_reports_row_splices(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let c5 = node_named(&fixture.game.borrow(), "c5");
    fixture.view.update(visual, |view, cx| {
        assert!(!view.rebuild_rows(None, cx));
        view.collapsed.insert(c5);
        view.collapsed_version = view.collapsed_version.wrapping_add(1);
        assert!(view.rebuild_rows(None, cx));
        assert_eq!(view.list_state.item_count(), view.rows.len());
        assert!(!view.rebuild_rows(None, cx));
        view.collapsed.remove(&c5);
        view.collapsed_version = view.collapsed_version.wrapping_add(1);
        assert!(view.rebuild_rows(None, cx));
        assert_eq!(view.list_state.item_count(), view.rows.len());
    });
}

fn scroll_list_to(fixture: &Fixture, visual: &mut VisualTestContext, item_ix: usize) {
    fixture.view.update(visual, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix,
            offset_in_item: px(0.0),
        });
        cx.notify();
    });
    settle(visual);
}

#[gpui::test]
async fn visible_selected_offset_requires_a_fully_visible_row(cx: &mut TestAppContext) {
    let (fixture, visual) = open_edited(cx, long_null_game(80));
    resize_to_window(visual);
    draw(visual);
    visual.simulate_keystrokes("end");
    settle(visual);
    let selected = fixture.game.borrow().selected();
    let row = row_of_node(&fixture, visual, selected);
    scroll_list_to(&fixture, visual, row);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.visible_selected_offset(selected))
            .is_some()
    );
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.selected_row_visible(row))
    );
    scroll_list_to(&fixture, visual, 0);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.visible_selected_offset(selected))
            .is_none()
    );
    assert!(
        !fixture
            .view
            .read_with(visual, |view, _| view.selected_row_visible(row))
    );
    assert!(
        !fixture
            .view
            .read_with(visual, |view, _| view.selected_row_visible(9999))
    );
}

#[gpui::test]
async fn keep_selected_offset_scrolls_the_selected_row_to_the_requested_offset(
    cx: &mut TestAppContext,
) {
    let pgn = cyclic_game(40);
    let (fixture, visual) = open_edited(cx, EditedGame::from_tree(parse_game(&pgn).tree));
    resize_to_window(visual);
    reload_path(&fixture, visual, &[0; 24]);
    settle(visual);
    scroll_selected_mid_list(&fixture, visual, 4);
    settle(visual);
    let selected = fixture.game.borrow().selected();
    fixture
        .view
        .update(visual, |view, _| view.keep_selected_offset(px(0.0)));
    settle(visual);
    let offset = fixture
        .view
        .read_with(visual, |view, _| view.visible_selected_offset(selected))
        .expect("selected row is visible after preserving offset");
    assert!(f32::from(offset).abs() < 1.0, "selected offset {offset:?}");
}

#[gpui::test]
async fn comment_keys_are_ignored_when_the_comment_field_is_not_focused(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 e5 *");
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    visual.simulate_keystrokes("d");
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    fixture.view.update(visual, |view, _| {
        assert!(
            view.comment
                .as_ref()
                .is_some_and(|edit| edit.node == selected)
        );
        if let Some(edit) = view.comment.as_mut() {
            edit._blur = None;
        }
    });
    visual.update(|window, cx| {
        let focus = fixture.view.read(cx).list_focus.clone();
        window.focus(&focus, cx);
    });
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.comment.is_some())
    );
    visual.simulate_keystrokes("right");
    assert_ne!(fixture.game.borrow().selected(), selected);
}

#[gpui::test]
async fn modified_enter_does_not_activate_an_open_context_menu(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let c5 = node_named(&fixture.game.borrow(), "c5");
    let c5_row = row_of_node(&fixture, visual, c5);
    select_via_reload(&fixture, visual, c5);
    click_row(visual, c5_row);
    visual.simulate_keystrokes("shift-f10");
    assert!(visual.debug_bounds("edit-context-menu").is_some());
    let before = fixture.game.borrow().tree().clone();
    visual.simulate_keystrokes("ctrl-enter");
    assert!(visual.debug_bounds("edit-context-menu").is_some());
    assert_eq!(fixture.game.borrow().tree(), &before);
    visual.simulate_keystrokes("escape");
}

#[gpui::test]
async fn move_panel_tab_shows_key_only_in_tooltip_and_description(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    draw(visual);
    let tab = visual
        .debug_bounds("game-panel-tab-moves")
        .expect("moves panel tab");
    let tree = a11y_tree(visual);
    let nodes = tree
        .get("nodes")
        .and_then(serde_json::Value::as_object)
        .expect("nodes");
    let tab_node = nodes
        .values()
        .find_map(|node| {
            let aria = node.get("aria")?;
            (aria.get("label").and_then(serde_json::Value::as_str) == Some("Moves")).then_some(aria)
        })
        .expect("moves tab accessible node");
    assert_eq!(
        tab_node
            .get("description")
            .and_then(serde_json::Value::as_str),
        Some("A")
    );
    assert!(!tree.to_string().contains("Moves a"), "{tree}");
    visual.simulate_mouse_move(tab.center(), None, Modifiers::none());
    visual.executor().advance_clock(Duration::from_millis(600));
    visual.run_until_parked();
    draw(visual);
    assert!(
        visual.debug_bounds("text-tooltip").is_some(),
        "panel tab shows its key in a tooltip"
    );
    let hovered = a11y_tree(visual);
    assert!(hovered.to_string().contains("Moves"), "{hovered}");
    let _ = fixture;
}

#[gpui::test]
async fn move_list_aligns_number_white_and_black_columns(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 e5 2. Nf3 Nc6 *");
    draw(visual);
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let e5 = node_named(&fixture.game.borrow(), "e5");
    let nf3 = node_named(&fixture.game.borrow(), "Nf3");
    let nc6 = node_named(&fixture.game.borrow(), "Nc6");
    let bounds = |visual: &mut VisualTestContext, id: String| {
        visual
            .debug_bounds(leak_id(id))
            .expect("move column bounds")
    };
    let number0 = bounds(visual, format!("edit-move-number-{e4}"));
    let number1 = bounds(visual, format!("edit-move-number-{nf3}"));
    let white0 = bounds(visual, format!("edit-move-{e4}"));
    let white1 = bounds(visual, format!("edit-move-{nf3}"));
    let black0 = bounds(visual, format!("edit-move-{e5}"));
    let black1 = bounds(visual, format!("edit-move-{nc6}"));
    assert_eq!(number0.origin.x, number1.origin.x);
    assert_eq!(white0.origin.x, white1.origin.x);
    assert_eq!(black0.origin.x, black1.origin.x);
    assert!(
        f32::from(black0.origin.x) >= f32::from(white0.origin.x) + 80.0,
        "black column starts after the white column"
    );
    let row = row_of_node(&fixture, visual, e4);
    let row_bounds = bounds(visual, format!("edit-notation-row-{row}"));
    assert_eq!(f32::from(row_bounds.size.height), 28.0);
}

#[gpui::test]
async fn selected_move_cell_is_the_only_selected_move_button(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 e5 *");
    let e4 = node_named(&fixture.game.borrow(), "e4");
    select_via_reload(&fixture, visual, e4);
    draw(visual);
    let tree = a11y_tree(visual);
    let nodes = tree
        .get("nodes")
        .and_then(serde_json::Value::as_object)
        .expect("nodes");
    let selected_for = |label: &str| {
        nodes.values().find_map(|node| {
            let aria = node.get("aria")?;
            if aria.get("label").and_then(serde_json::Value::as_str) != Some(label) {
                return None;
            }
            Some(aria.get("selected").and_then(serde_json::Value::as_bool))
        })
    };
    assert_eq!(selected_for("Move 1. e4"), Some(Some(true)));
    assert_eq!(selected_for("Move e5"), Some(Some(false)));
}

#[gpui::test]
async fn splice_changed_rows_rejects_only_unchanged_ranges(cx: &mut TestAppContext) {
    use super::build_notation_rows::NotationRow;
    use kingfisher_domain::game_tree::Outcome;
    let (fixture, visual) = open(cx, "1. e4 *");
    let row = |outcome| NotationRow {
        kind: RowKind::Result(outcome),
        depth: 0,
        node: None,
        collapsed: false,
    };
    let old = vec![
        row(Outcome::WhiteWins),
        row(Outcome::Draw),
        row(Outcome::BlackWins),
    ];
    let same = old.clone();
    let deleted = vec![row(Outcome::WhiteWins), row(Outcome::BlackWins)];
    fixture.view.update(visual, |view, _| {
        view.rows = old;
        view.list_state.reset(3);
        assert!(!view.splice_changed_rows(&same));
        assert!(view.splice_changed_rows(&deleted));
        assert_eq!(view.list_state.item_count(), 2);
    });
}

#[gpui::test]
async fn context_menu_marks_only_the_active_choice_and_hides_empty_keys(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let c5 = node_named(&fixture.game.borrow(), "c5");
    let c5_row = row_of_node(&fixture, visual, c5);
    right_click_row(visual, c5_row);
    draw(visual);
    assert!(visual.debug_bounds("edit-menu-key-delete").is_some());
    assert!(visual.debug_bounds("edit-menu-key-promote").is_none());
    let selected = |visual: &mut VisualTestContext, label: &str| {
        let tree = a11y_tree(visual);
        let nodes = tree
            .get("nodes")
            .and_then(serde_json::Value::as_object)
            .expect("nodes");
        nodes.values().find_map(|node| {
            let aria = node.get("aria")?;
            (aria.get("label").and_then(serde_json::Value::as_str) == Some(label))
                .then(|| aria.get("selected").and_then(serde_json::Value::as_bool))
                .flatten()
        })
    };
    assert_eq!(selected(visual, "Promote"), Some(true));
    assert_eq!(selected(visual, "Delete from here"), Some(false));
    visual.simulate_keystrokes("down");
    draw(visual);
    assert_eq!(selected(visual, "Promote"), Some(false));
    assert_eq!(selected(visual, "Make main line"), Some(true));
}

#[gpui::test]
async fn notation_rows_indent_by_depth_and_report_collapsed_state(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    draw(visual);
    let (row_index, depth, node) = fixture.view.read_with(visual, |view, _| {
        view.rows
            .iter()
            .enumerate()
            .find_map(|(index, row)| {
                (matches!(row.kind, RowKind::VariationStart)).then_some((
                    index,
                    row.depth,
                    row.node.expect("node"),
                ))
            })
            .expect("variation row")
    });
    let row = visual
        .debug_bounds(leak_id(format!("edit-notation-row-{row_index}")))
        .expect("row bounds");
    let toggle = visual
        .debug_bounds(leak_id(format!("edit-variation-toggle-{node}")))
        .expect("toggle bounds");
    let expected = 8.0 + depth as f32 * 16.0;
    assert!(
        (f32::from(toggle.origin.x - row.origin.x) - expected).abs() < 0.5,
        "indent {} expected {expected}",
        f32::from(toggle.origin.x - row.origin.x)
    );
    let expanded_for = |visual: &mut VisualTestContext, label: &str| {
        let tree = a11y_tree(visual);
        let nodes = tree
            .get("nodes")
            .and_then(serde_json::Value::as_object)
            .expect("nodes");
        nodes.values().find_map(|node| {
            let aria = node.get("aria")?;
            (aria.get("label").and_then(serde_json::Value::as_str) == Some(label))
                .then(|| aria.get("expanded").and_then(serde_json::Value::as_bool))
                .flatten()
        })
    };
    assert_eq!(expanded_for(visual, "Collapse variation"), Some(true));
    visual.simulate_click(toggle.center(), Modifiers::none());
    draw(visual);
    assert_eq!(expanded_for(visual, "Expand variation"), Some(false));
}

#[gpui::test]
async fn start_position_change_with_same_selection_reports_position_event(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 *");
    reload_path(&fixture, visual, &[]);
    fixture.events.borrow_mut().clear();
    fixture.view.update(visual, |view, cx| {
        view.update_game(cx, |game| {
            game.replace_start(
                StartPosition::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").expect("fen"),
            )
            .expect("valid start");
        });
    });
    let events = fixture.events.borrow().clone();
    assert!(
        events.contains(&EditGameEvent::ContentChanged),
        "{events:?}"
    );
    assert!(
        events.contains(&EditGameEvent::PositionChanged),
        "{events:?}"
    );
}

#[gpui::test]
async fn content_change_above_keeps_the_selected_row_on_screen(cx: &mut TestAppContext) {
    let pgn = cyclic_game(40).replacen("1. Nf3 Nf6 ", "1. Nf3 Nf6 (1... d5 2. d4) ", 1);
    let (fixture, visual) = open(cx, &pgn);
    resize_to_window(visual);
    reload_path(&fixture, visual, &[0; 12]);
    scroll_selected_mid_list(&fixture, visual, 4);
    let selected = fixture.game.borrow().selected();
    let before = selected_row_bounds(&fixture, visual);
    let variation = node_named(&fixture.game.borrow(), "d5");
    fixture.view.update(visual, |view, cx| {
        view.update_game(cx, |game| {
            game.delete(variation).expect("delete variation");
        });
    });
    settle(visual);
    assert_eq!(fixture.game.borrow().selected(), selected);
    let after = selected_row_bounds(&fixture, visual);
    assert_eq!(after, before);
}

#[gpui::test]
async fn side_panel_keys_and_accessors_are_safe(cx: &mut TestAppContext) {
    use super::GamePanel;
    use gpui::{KeyDownEvent, Keystroke};
    fn key_event(key: &str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::none(),
                key: key.to_owned(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        }
    }
    let (fixture, visual) = open(cx, GAME);
    fixture.view.update(visual, |view, cx| {
        assert_eq!(view.panel(), GamePanel::Moves);
        view.show_panel(GamePanel::Moves, cx);
        view.panel_tab_key(GamePanel::Moves, &key_event("enter"), cx);
        view.panel_tab_key(GamePanel::Moves, &key_event("space"), cx);
        view.panel_tab_key(GamePanel::Moves, &key_event("x"), cx);
        view.panel_tab_key(
            GamePanel::Moves,
            &KeyDownEvent {
                keystroke: Keystroke {
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::none()
                    },
                    key: "enter".to_owned(),
                    key_char: None,
                },
                is_held: false,
                prefer_character_input: false,
            },
            cx,
        );
    });
    draw(visual);
}

#[gpui::test]
async fn new_child_move_reveals_the_next_row_instead_of_keeping_the_old_offset(
    cx: &mut TestAppContext,
) {
    let pgn = cyclic_game(40);
    let (fixture, visual) = open(cx, &pgn);
    resize_to_window(visual);
    reload_path(&fixture, visual, &[0; 20]);
    scroll_selected_mid_list(&fixture, visual, 0);
    let old_bounds = selected_row_bounds(&fixture, visual);
    let old_selected = fixture.game.borrow().selected();
    let mv = "e2e4"
        .parse::<shakmaty::uci::UciMove>()
        .expect("uci")
        .to_move(&shakmaty::Chess::new())
        .expect("legal");
    fixture.view.update(visual, |view, cx| {
        view.update_game(cx, |game| {
            game.play_move(mv, kingfisher_app::edit_game::PlayChoice::NewVariation)
                .expect("variation");
        });
    });
    settle(visual);
    assert_ne!(fixture.game.borrow().selected(), old_selected);
    let new_bounds = selected_row_bounds(&fixture, visual);
    assert!(
        new_bounds.origin.y > old_bounds.origin.y,
        "new row {new_bounds:?} should stay below old row {old_bounds:?}"
    );
}

#[gpui::test]
async fn opening_appears_at_the_head_of_the_move_list_and_follows_the_selection(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, "1. e4 e5 2. Nf3 Nc6 3. Bc4 *");
    reload_path(&fixture, visual, &[0, 0, 0, 0, 0]);
    draw(visual);
    let tree = serde_json::to_string(&a11y_tree(visual)).unwrap_or_default();
    assert!(tree.contains("C50 Italian Game"), "{tree}");
    let opening = visual
        .debug_bounds("edit-opening-text")
        .expect("opening text");
    let list = visual
        .debug_bounds("edit-notation-list-box")
        .expect("move list");
    assert!(opening.origin.y < list.origin.y);
    reload_path(&fixture, visual, &[0]);
    draw(visual);
    let tree = serde_json::to_string(&a11y_tree(visual)).unwrap_or_default();
    assert!(tree.contains("B00 King's Pawn Game"), "{tree}");
    assert!(!tree.contains("Italian Game"), "{tree}");
}

#[gpui::test]
async fn large_text_leaves_every_panel_tab_and_some_moves_in_sight(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, "1. e4 e5 2. Nf3 Nc6 *");
    visual.update(|_, cx| {
        let settings = ThemeSettings {
            base_font_size: 20.0,
            ..ThemeSettings::default()
        };
        apply_theme(cx, settings, false);
        Language::French.apply(cx);
    });
    visual.simulate_resize(size(px(744.0), px(480.0)));
    draw(visual);
    draw(visual);
    let tabs = visual.debug_bounds("game-panel-tabs").expect("tabs");
    let info = visual.debug_bounds("game-panel-tab-info").expect("a tab");
    assert!(info.right() <= tabs.right(), "{info:?} {tabs:?}");
    let list = visual
        .debug_bounds("edit-notation-list-box")
        .expect("moves");
    assert!(list.size.height >= px(100.0), "{list:?}");
}

#[gpui::test]
async fn opening_truncates_in_a_narrow_panel_with_a_tooltip(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. b4 Nf6 2. Bb2 g6 3. e4 *");
    reload_path(&fixture, visual, &[0; 6]);
    visual.simulate_resize(size(px(340.0), px(700.0)));
    visual.run_until_parked();
    draw(visual);
    let slot = visual
        .debug_bounds("edit-notation-opening")
        .expect("opening slot");
    let text = visual
        .debug_bounds("edit-opening-text")
        .expect("opening text");
    assert!(text.size.width <= slot.size.width);
    let expected = "A00 Polish Opening: King's Indian Variation, Schiffler Attack";
    let tree = serde_json::to_string(&a11y_tree(visual)).unwrap_or_default();
    assert!(tree.contains(expected), "{tree}");
    visual.simulate_mouse_move(text.center(), None, Modifiers::none());
    draw(visual);
    assert!(visual.debug_bounds("edit-opening-tooltip").is_some());
    let hovered = serde_json::to_string(&a11y_tree(visual)).unwrap_or_default();
    assert!(hovered.contains(expected), "{hovered}");
    visual.simulate_mouse_move(point(px(1.0), px(1.0)), None, Modifiers::none());
    draw(visual);
    assert!(visual.debug_bounds("edit-opening-tooltip").is_none());
    visual.simulate_mouse_move(text.center(), None, Modifiers::none());
    draw(visual);
    assert!(visual.debug_bounds("edit-opening-tooltip").is_some());
}

#[gpui::test]
async fn missing_opening_keeps_the_move_list_in_the_same_place(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 e5 2. Nf3 Nc6 3. Bc4 *");
    reload_path(&fixture, visual, &[0, 0, 0, 0, 0]);
    draw(visual);
    let list_with_opening = visual
        .debug_bounds("edit-notation-list-box")
        .expect("list with opening");
    let slot_with_opening = visual
        .debug_bounds("edit-notation-opening")
        .expect("opening slot");
    fixture.view.update(visual, |view, cx| {
        view.update_game(cx, |game| {
            game.replace_start(
                StartPosition::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").expect("fen"),
            )
            .expect("custom start");
        });
    });
    draw(visual);
    assert!(visual.debug_bounds("edit-opening-text").is_none());
    let list_without_opening = visual
        .debug_bounds("edit-notation-list-box")
        .expect("list without opening");
    let slot_without_opening = visual
        .debug_bounds("edit-notation-opening")
        .expect("empty opening slot");
    assert_eq!(list_with_opening, list_without_opening);
    assert_eq!(slot_with_opening, slot_without_opening);
}

#[gpui::test]
async fn starting_position_shows_no_opening_text_and_keeps_row_height(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, "1. e4 e5 2. Nf3 Nc6 3. Bc4 *");
    draw(visual);
    assert!(visual.debug_bounds("edit-notation-opening").is_some());
    assert!(visual.debug_bounds("edit-opening-text").is_none());
    let empty_tree = a11y_tree(visual).to_string();
    assert!(!empty_tree.contains("Extra"), "{empty_tree}");
    assert!(!empty_tree.contains("Starting Position"), "{empty_tree}");
    let empty_slot = visual
        .debug_bounds("edit-notation-opening")
        .expect("empty opening slot");
    let empty_list = visual
        .debug_bounds("edit-notation-list-box")
        .expect("list at start");
    reload_path(&fixture, visual, &[0, 0, 0, 0, 0]);
    draw(visual);
    let text = visual
        .debug_bounds("edit-opening-text")
        .expect("named opening text");
    let filled_slot = visual
        .debug_bounds("edit-notation-opening")
        .expect("named opening slot");
    let filled_list = visual
        .debug_bounds("edit-notation-list-box")
        .expect("list with opening");
    assert_eq!(empty_slot.size.height, filled_slot.size.height);
    assert_eq!(empty_slot.origin.y, filled_slot.origin.y);
    assert_eq!(empty_list.origin.y, filled_list.origin.y);
    assert!(text.origin.x >= filled_slot.origin.x);
    let _ = fixture;
}

#[gpui::test]
async fn a_low_window_still_shows_some_moves_beside_the_analysis(cx: &mut TestAppContext) {
    struct Tall;
    impl gpui::Render for Tall {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::div().h(gpui::px(300.0)).flex_none()
        }
    }
    let (fixture, visual) = open(cx, GAME);
    let tall = visual.new(|_| Tall);
    fixture
        .view
        .update(visual, |view, cx| view.set_analysis_panel(tall.into(), cx));
    visual.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(420.0)));
    visual.run_until_parked();
    let list = visual.debug_bounds("edit-notation-list-box").expect("list");
    assert!(list.size.height > gpui::px(100.0), "{:?}", list.size);
}
