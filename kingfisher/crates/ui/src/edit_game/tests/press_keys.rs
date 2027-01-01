//! Keys and buttons that go through and change the game.

use super::*;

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
        view.show_panel(super::super::GamePanel::Report, cx);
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
