//! The pages of the window and the bar that switches them.

use super::*;

#[gpui::test]
async fn opens_window_with_start_tab_and_nothing_to_save(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace").is_some());
    assert!(visual.debug_bounds("tab-bar").is_some());
    assert!(visual.debug_bounds("start-page").is_some());
    assert!(visual.debug_bounds("workspace-toolbar").is_none());
    assert!(visual.debug_bounds("start-new-game").is_some());
    assert!(visual.debug_bounds("start-open-file").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Kingfisher"));
    let parsed: serde_json::Value = serde_json::from_str(&tree).expect("tree json");
    assert_eq!(
        parsed
            .get("frame")
            .and_then(|frame| frame.get("window_title"))
            .and_then(serde_json::Value::as_str),
        Some("Kingfisher")
    );
    let window_label = parsed
        .get("nodes")
        .and_then(serde_json::Value::as_object)
        .and_then(|nodes| {
            nodes.values().find_map(|node| {
                let aria = node.get("aria")?;
                (aria.get("role").and_then(serde_json::Value::as_str) == Some("Window"))
                    .then(|| aria.get("label").and_then(serde_json::Value::as_str))
                    .flatten()
            })
        });
    assert_eq!(window_label, Some("Kingfisher"));
    let root = handle.root(cx).expect("root handle");
    let tab_count = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(tab_count, 1);
}

#[gpui::test]
async fn new_game_opens_a_game_tab_with_editable_board(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("analysis-view").is_some());
    let root = handle.root(cx).expect("root");
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(len, 2);
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::NewGame)
    ));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(len, 3);
}

#[gpui::test]
async fn pages_bar_switches_hides_tabs_stops_and_restarts_analysis(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "pages.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    for id in ["sidebar-board", "sidebar-files", "sidebar-engines"] {
        assert!(visual.debug_bounds(id).is_some(), "missing {id}");
    }
    assert!(visual.debug_bounds("tab-bar").is_some());
    let starts = harness.analysis.starts();
    assert_eq!(starts, 1);
    // Leaving Board finishes the typed comment and stops analysis.
    visual.simulate_keystrokes("right d");
    visual.run_until_parked();
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_input("hello");
    visual.run_until_parked();
    click_debug(&mut visual, "sidebar-files");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    assert!(visual.debug_bounds("tab-bar").is_none());
    assert!(visual.debug_bounds("workspace-toolbar").is_none());
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    assert_eq!(harness.analysis.drop_count(), 1);
    let root = handle.root(cx).expect("root");
    let comment_saved = root.read_with(cx, |ws, _| {
        let tab = ws.tabs.active_tab().expect("active tab");
        let game = tab.content().as_game().expect("game");
        game.tree().node(game.selected()).is_some_and(|node| {
            node.comments()
                .iter()
                .any(|comment| comment.contains("hello"))
        }) || game.tree().node(game.tree().root()).is_some_and(|node| {
            node.comments()
                .iter()
                .any(|comment| comment.contains("hello"))
        })
    });
    assert!(comment_saved);
    // Switching to Engines keeps Board hidden; returning to Board restarts analysis.
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engines-page").is_some());
    assert!(visual.debug_bounds("files-page").is_none());
    assert_eq!(harness.analysis.starts(), starts);
    click_debug(&mut visual, "sidebar-board");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("game-panel-tabs").is_some());
    assert!(visual.debug_bounds("game-panel-tab-moves").is_some());
    assert_eq!(harness.analysis.starts(), starts + 1);
    // Ctrl/Cmd+Shift+B toggles the left bar; other sidebar keys switch pages.
    visual.simulate_keystrokes("ctrl-shift-b");
    draw(&mut visual);
    assert!(visual.debug_bounds("sidebar").is_none());
    visual.simulate_keystrokes("ctrl-shift-b");
    draw(&mut visual);
    assert!(visual.debug_bounds("sidebar").is_some());
    visual.simulate_keystrokes("ctrl-shift-f");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    visual.simulate_keystrokes("ctrl-shift-e");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engines-page").is_some());
    // The side panel tab can be activated by key and click.
    click_debug(&mut visual, "sidebar-board");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("a");
    draw(&mut visual);
    assert!(visual.debug_bounds("game-panel-tab-moves").is_some());
    click_debug(&mut visual, "game-panel-tab-moves");
}

fn key_event(key: &str, shift: bool) -> gpui::KeyDownEvent {
    gpui::KeyDownEvent {
        keystroke: gpui::Keystroke {
            modifiers: Modifiers {
                shift,
                ..Modifiers::none()
            },
            key: key.to_owned(),
            key_char: None,
        },
        is_held: false,
        prefer_character_input: false,
    }
}

#[gpui::test]
async fn sidebar_entries_hide_shortcut_text_and_show_it_in_tooltip_and_description(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let board = visual
        .debug_bounds("sidebar-board")
        .expect("board sidebar item");
    assert!(
        f32::from(board.size.height) < 56.0,
        "sidebar entry should shrink without the hint line: {board:?}"
    );
    let tree: serde_json::Value =
        serde_json::from_str(&a11y(&mut visual)).expect("accessibility tree");
    let board_node = tree
        .get("nodes")
        .and_then(serde_json::Value::as_object)
        .and_then(|nodes| {
            nodes.values().find(|node| {
                node.get("aria")
                    .and_then(|aria| aria.get("label"))
                    .and_then(serde_json::Value::as_str)
                    == Some("Board")
            })
        })
        .and_then(|node| node.get("aria"))
        .expect("board accessible node");
    assert_eq!(
        board_node
            .get("description")
            .and_then(serde_json::Value::as_str),
        Some("Ctrl+Shift+G")
    );
    visual.simulate_mouse_move(board.center(), None, Modifiers::none());
    visual.executor().advance_clock(Duration::from_millis(600));
    visual.run_until_parked();
    draw(&mut visual);
    assert!(
        visual.debug_bounds("text-tooltip").is_some(),
        "sidebar entry shows shortcut in its tooltip"
    );
    let hovered = a11y(&mut visual);
    assert!(hovered.contains("Ctrl+Shift+G"), "{hovered}");
    // German titles fit without clipping inside the sidebar entries.
    cx.update(|cx| Language::German.apply(cx));
    draw(&mut visual);
    for (id, title) in [
        ("sidebar-board", "Brett"),
        ("sidebar-files", "Dateien"),
        ("sidebar-engines", "Engines"),
    ] {
        let item = visual.debug_bounds(id).expect("sidebar item");
        let title_id: &'static str = Box::leak(
            format!("sidebar-title-{}", id.trim_start_matches("sidebar-")).into_boxed_str(),
        );
        let title_bounds = visual.debug_bounds(title_id).expect("sidebar title");
        assert!(title_bounds.size.width <= item.size.width, "{title}");
        assert!(
            title_bounds.origin.x >= item.origin.x
                && title_bounds.origin.x + title_bounds.size.width
                    <= item.origin.x + item.size.width
        );
    }
    let _ = handle;
}

#[gpui::test]
async fn sidebar_accessor_keyboard_and_same_page_switching_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.sidebar_visible()));
    // Clicking the active Board item keeps the page and focuses it again.
    click_debug(&mut visual, "sidebar-board");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    // Keyboard activation switches pages and ignores modified or other keys.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.sidebar_key(
            crate::open_window::show_page::Section::Page(crate::open_window::Page::Board),
            &key_event("enter", false),
            cx,
        );
        ws.sidebar_key(
            crate::open_window::show_page::Section::Page(crate::open_window::Page::Files),
            &key_event("space", false),
            cx,
        );
        ws.sidebar_key(
            crate::open_window::show_page::Section::Page(crate::open_window::Page::Engines),
            &key_event("enter", true),
            cx,
        );
        ws.sidebar_key(
            crate::open_window::show_page::Section::Page(crate::open_window::Page::Board),
            &key_event("x", false),
            cx,
        );
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.sidebar_key(
            crate::open_window::show_page::Section::Page(crate::open_window::Page::Board),
            &key_event("space", false),
            cx,
        );
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
}

#[gpui::test]
async fn sidebar_visibility_is_remembered_across_a_restart(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-shift-b");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("sidebar").is_none());
    let _ = handle;
    let restarted = harness.restarted();
    let (handle2, mut visual2) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    let root = handle2.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.sidebar_visible()));
    assert!(visual2.debug_bounds("sidebar").is_none());
}
