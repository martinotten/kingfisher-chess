//! Moves and marks made on the board, and the events they cause.

use super::*;

fn root_children(game: &EditedGame) -> Vec<NodeId> {
    game.tree()
        .children(game.tree().root())
        .map(|children| children.to_vec())
        .unwrap_or_default()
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
