//! What the window does before the last session is read.

use super::*;

const SESSION_FILE: &str = "unsaved.pgn";

async fn session_with_unsaved_work(cx: &mut TestAppContext, harness: &Harness) -> Vec<u8> {
    let path = prepare_single(harness, SESSION_FILE);
    session_after_edit(cx, harness, &path).await
}

#[gpui::test]
async fn nothing_can_be_opened_before_the_session_is_read(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace").is_some());
    for control in ["start-page", "tab-bar", "workspace-toolbar", "sidebar"] {
        assert!(visual.debug_bounds(control).is_none(), "{control} is shown");
    }
    visual.simulate_keystrokes("ctrl-n");
    pump_ui(&mut visual);
    let root = handle.root(cx).expect("root handle");
    root.read_with(cx, |ws, _| {
        assert_eq!(ws.tabs.len(), 1);
        assert!(!ws.active_game_present());
    });

    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    root.read_with(cx, |ws, _| assert!(ws.active_game_present()));
}

#[gpui::test]
async fn quitting_before_the_session_is_read_keeps_the_unsaved_work(cx: &mut TestAppContext) {
    let first = Harness::new();
    let before = session_with_unsaved_work(cx, &first).await;
    let harness = first.restarted();
    harness.fs.set_session(&before);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    assert!(!visual.simulate_close());
    visual.run_until_parked();
    assert!(handle.root(cx).is_ok(), "closing waits for the session");
    assert_eq!(harness.fs.session().as_deref(), Some(before.as_slice()));

    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(
        visual.debug_bounds("dialog-choice-save_all").is_some(),
        "the waiting quit asks about the restored work"
    );
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    let kept = harness.fs.session().expect("session");
    let kept = String::from_utf8(kept).expect("text");
    assert!(kept.contains(SESSION_FILE), "{kept}");
}
