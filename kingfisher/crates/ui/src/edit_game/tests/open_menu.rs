//! The menu of a move.

use super::*;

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
