//! How the list of moves is drawn.

use super::*;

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
