//! The board with its players, panels and opening name.

use super::*;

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
async fn side_panel_keys_and_accessors_are_safe(cx: &mut TestAppContext) {
    use super::super::GamePanel;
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
