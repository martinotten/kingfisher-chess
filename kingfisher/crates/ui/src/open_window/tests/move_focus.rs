//! Reaching every control with the Tab key as a person presses it.

use std::collections::BTreeSet;

use super::*;
use crate::open_window::Page;

type Node = serde_json::Value;

fn nodes(visual: &mut VisualTestContext) -> (serde_json::Map<String, Node>, Option<String>) {
    let tree: Node = serde_json::from_str(&a11y(visual)).expect("tree json");
    let focus = tree["gpui_focus"].as_str().map(str::to_owned);
    (tree["nodes"].as_object().expect("nodes").clone(), focus)
}

fn label(node: &Node) -> String {
    node["aria"]["label"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Label of the control that has the keyboard.
fn focused(visual: &mut VisualTestContext) -> String {
    draw(visual);
    let (nodes, focus) = nodes(visual);
    focus
        .and_then(|id| nodes.get(&id).map(label))
        .unwrap_or_default()
}

/// Labels of all buttons that can be used at the moment.
fn usable_buttons(visual: &mut VisualTestContext) -> BTreeSet<String> {
    let (nodes, _) = nodes(visual);
    nodes
        .values()
        .filter(|node| node["aria"]["role"] == "Button")
        .filter(|node| node["aria"]["description"] != "Disabled")
        .map(label)
        .collect()
}

/// Presses `key` until the focus is back where the walk began.
fn walk(visual: &mut VisualTestContext, key: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for _ in 0..80 {
        visual.simulate_keystrokes(key);
        seen.insert(focused(visual));
    }
    seen
}

fn assert_all_reached(visual: &mut VisualTestContext, place: &str) {
    let buttons = usable_buttons(visual);
    assert!(!buttons.is_empty(), "{place}");
    for key in ["tab", "shift-tab"] {
        let seen = walk(visual, key);
        let missed: Vec<_> = buttons.difference(&seen).collect();
        assert!(
            missed.is_empty(),
            "{place}, {key}: {missed:?} not in {seen:?}"
        );
    }
}

/// Every button of the dialog is reached and nothing behind it.
fn assert_kept_inside(visual: &mut VisualTestContext, buttons: &[&str]) {
    for key in ["tab", "shift-tab"] {
        let seen = walk(visual, key);
        for button in buttons {
            assert!(seen.contains(*button), "{key}: {button} not in {seen:?}");
        }
        for behind in ["Files", "Engines", "New"] {
            assert!(!seen.contains(behind), "{key} left the dialog: {seen:?}");
        }
    }
}

#[gpui::test]
async fn tab_reaches_every_button_of_every_section(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_all_reached(&mut visual, "start page");
    for (keys, place) in [
        ("ctrl-n", "game"),
        ("ctrl-shift-p", "play setup"),
        ("ctrl-shift-f", "files"),
        ("ctrl-shift-e", "engines"),
    ] {
        visual.simulate_keystrokes(keys);
        settle(&mut visual, &harness);
        draw(&mut visual);
        assert_all_reached(&mut visual, place);
    }
}

#[gpui::test]
async fn a_button_reached_with_tab_works_with_enter_and_space(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for (page, button, key, dialog) in [
        ("ctrl-shift-f", "New file", "enter", "files-dialog"),
        ("ctrl-shift-f", "New folder", "space", "files-dialog"),
    ] {
        visual.simulate_keystrokes(page);
        settle(&mut visual, &harness);
        for _ in 0..80 {
            if focused(&mut visual) == button {
                break;
            }
            visual.simulate_keystrokes("tab");
        }
        assert_eq!(focused(&mut visual), button);
        visual.simulate_keystrokes(key);
        draw(&mut visual);
        assert!(visual.debug_bounds(dialog).is_some(), "{button} with {key}");
        assert_kept_inside(&mut visual, &["Cancel"]);
        visual.simulate_keystrokes("escape");
        settle(&mut visual, &harness);
        draw(&mut visual);
        assert!(visual.debug_bounds(dialog).is_none());
        handle
            .update(&mut visual, |ws, window, cx| {
                assert_eq!(ws.page(), Page::Files);
                let files = ws.browse_view.read(cx).focus_handle(cx);
                assert!(
                    files.contains_focused(window, cx),
                    "the page has the keyboard back"
                );
            })
            .expect("workspace open");
    }
}

#[gpui::test]
async fn questions_about_unsaved_games_keep_the_focus(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "focus.pgn");
    let (_handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("ctrl-w");
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let choices = usable_buttons(&mut visual);
    assert!(choices.contains("Cancel"), "{choices:?}");
    assert_kept_inside(&mut visual, &["Cancel", "Save"]);
}

/// Presses Tab until the button has the keyboard.
fn tab_to(visual: &mut VisualTestContext, button: &str) {
    for _ in 0..80 {
        if focused(visual) == button {
            return;
        }
        visual.simulate_keystrokes("tab");
    }
    panic!("{button} is never reached");
}

#[gpui::test]
async fn removing_an_engine_starts_on_cancel_and_ends_with_escape(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/engines/first")])));
    visual.simulate_keystrokes("ctrl-shift-e");
    settle(&mut visual, &harness);
    tab_to(&mut visual, "Add engine from file…");
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    let count = |visual: &mut VisualTestContext| {
        workspace_click(&handle, visual, |ws, _| ws.play_engine_choices().len())
    };
    assert_eq!(count(&mut visual), 1);

    tab_to(&mut visual, "Remove");
    visual.simulate_keystrokes("enter");
    assert_eq!(focused(&mut visual), "Cancel");
    assert_kept_inside(&mut visual, &["Cancel", "Remove"]);
    visual.simulate_keystrokes("escape");
    draw(&mut visual);
    assert!(visual.debug_bounds("engines-dialog").is_none());
    assert_eq!(count(&mut visual), 1);

    tab_to(&mut visual, "Remove");
    visual.simulate_keystrokes("enter");
    tab_to(&mut visual, "Remove");
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    assert_eq!(count(&mut visual), 0);
}

#[gpui::test]
async fn enter_on_cancel_of_the_game_chooser_opens_nothing(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("two.pgn");
    harness.fs.put(
        &path,
        "[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *\n",
    );
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    assert_kept_inside(&mut visual, &["Cancel"]);
    tab_to(&mut visual, "Cancel");
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_none());
    workspace_click(&handle, &mut visual, |ws, _| {
        assert!(!ws.active_game_present(), "nothing was opened");
    });
}
