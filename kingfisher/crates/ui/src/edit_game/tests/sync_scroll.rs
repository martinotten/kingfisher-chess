//! The chosen move stays in sight.

use super::*;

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
async fn splice_changed_rows_rejects_only_unchanged_ranges(cx: &mut TestAppContext) {
    use super::super::build_notation_rows::NotationRow;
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
