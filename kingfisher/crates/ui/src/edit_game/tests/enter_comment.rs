//! Writing a comment below a move.

use super::*;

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

fn selected_comments(fixture: &Fixture, node: NodeId) -> Vec<String> {
    comments_of(fixture, node)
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
