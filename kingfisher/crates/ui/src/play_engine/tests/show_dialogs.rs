//! Tests for dialogs.

use super::*;

#[gpui::test]
async fn resign_asks_a_question_and_buttons_and_escape_work(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-resign");
    assert!(visual.debug_bounds("play-resign-dialog").is_some());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Resign the game?",
            "Do you really want to resign?",
            "Resign",
            "Cancel",
        ],
    );
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Resign))
    );
    click(visual, "play-resign-cancel");
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Resign))
    );
    assert!(focused_is_board(&fixture.view, visual));
    click(visual, "play-resign");
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(focused_is_board(&fixture.view, visual));
    click(visual, "play-resign");
    click(visual, "play-resign-confirm");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Resign))
    );
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(focused_is_board(&fixture.view, visual));
}

fn resigned(fixture: &Fixture) -> bool {
    fixture
        .tab
        .borrow()
        .actions
        .iter()
        .any(|action| matches!(action, PlayAction::Resign))
}

#[gpui::test]
async fn resign_dialog_buttons_are_reachable_with_tab(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-resign");
    let cancel = bounds(visual, "play-resign-cancel");
    let confirm = bounds(visual, "play-resign-confirm");
    assert!(cancel.origin.x < confirm.origin.x);
    // Cancel comes first, then the confirming button, then Cancel again.
    visual.simulate_keystrokes("tab tab space");
    draw(visual);
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(!resigned(&fixture), "Cancel does not resign");
    click(visual, "play-resign");
    visual.simulate_keystrokes("shift-tab tab tab");
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(resigned(&fixture), "the second button resigns");
}
