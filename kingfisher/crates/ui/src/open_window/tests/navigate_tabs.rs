//! Going through the tabs with keys and mouse.

use super::*;

#[gpui::test]
async fn tab_bar_keyboard_switches_and_reorders_tabs(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let root = handle.root(cx).expect("root");
    let ids = tab_ids(&handle, cx);
    assert_eq!(ids.len(), 4);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[3]));
    visual.simulate_keystrokes("ctrl-tab");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[0]));
    visual.simulate_keystrokes("ctrl-shift-tab ctrl-2");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[1]));
    visual.simulate_keystrokes("ctrl-shift-right");
    settle(&mut visual, &harness);
    assert_eq!(tab_ids(&handle, cx), vec![ids[0], ids[2], ids[1], ids[3]]);
    visual.simulate_keystrokes("ctrl-shift-left");
    settle(&mut visual, &harness);
    assert_eq!(tab_ids(&handle, cx), ids);
}

#[gpui::test]
async fn tab_bar_keyboard_closes_and_reopens_a_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let root = handle.root(cx).expect("root");
    let ids = tab_ids(&handle, cx);
    visual.simulate_keystrokes("ctrl-2 ctrl-w");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(ids[1]).is_none()));
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 4);
    let reopened = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    assert_ne!(reopened, ids[1]);
}

fn tab_ids(
    handle: &WindowHandle<Workspace>,
    cx: &mut TestAppContext,
) -> Vec<kingfisher_app::arrange_tabs::TabId> {
    handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    })
}

#[gpui::test]
async fn tab_bar_mouse_close_middle_drag_and_scrolling(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let ids: Vec<_> = root.read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    draw(&mut visual);
    let close_id = format!("tab-close-{}", ids[0]);
    click_debug(&mut visual, Box::leak(close_id.into_boxed_str()));
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(ids[0]).is_none()));
    let victim = root
        .read_with(cx, |ws, _| ws.tabs.tabs().first().map(|tab| tab.id()))
        .expect("tab");
    draw(&mut visual);
    let bounds = visual
        .debug_bounds(Box::leak(format!("tab-{victim}").into_boxed_str()))
        .expect("tab bounds");
    visual.simulate_mouse_down(bounds.center(), MouseButton::Middle, Modifiers::none());
    visual.simulate_mouse_up(bounds.center(), MouseButton::Middle, Modifiers::none());
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(victim).is_none()));
    drag_first_tab_onto_second(&handle, &mut visual, cx, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("tab-strip").is_some());
    assert!(visual.debug_bounds("tab-new").is_some());
}

fn drag_first_tab_onto_second(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    cx: &mut TestAppContext,
    harness: &Harness,
) {
    draw(visual);
    let ordered: Vec<_> = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    let first = visual
        .debug_bounds(Box::leak(format!("tab-{}", ordered[0]).into_boxed_str()))
        .expect("first tab");
    let second = visual
        .debug_bounds(Box::leak(format!("tab-{}", ordered[1]).into_boxed_str()))
        .expect("second tab");
    visual.simulate_mouse_down(first.center(), MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_move(second.center(), Some(MouseButton::Left), Modifiers::none());
    visual.simulate_mouse_up(second.center(), MouseButton::Left, Modifiers::none());
    pump_ui(visual);
    settle(visual, harness);
    let reordered: Vec<_> = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    assert_eq!(reordered[0], ordered[1]);
}

#[gpui::test]
async fn ctrl_tab_switches_rendered_tabs_and_digits_clamp_from_real_focus(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "cycle.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("start-page").is_none());
    // Put focus where a person has it: on the board inside the game view.
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    visual.simulate_click(board.center(), Modifiers::none());
    pump_ui(&mut visual);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-tab");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    assert!(visual.debug_bounds("edit-game-view").is_none());
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    visual.simulate_keystrokes("ctrl-shift-tab");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(file_id));
    visual.simulate_keystrokes("ctrl-1");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    visual.simulate_keystrokes("alt-9");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(file_id));
    visual.simulate_keystrokes("ctrl-1 alt-5");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    visual.simulate_keystrokes("ctrl-1");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("ctrl-pagedown ctrl-pageup");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
}

#[gpui::test]
async fn ctrl_t_opens_start_and_global_shortcuts_work_from_every_focus(cx: &mut TestAppContext) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/stockfish", "Stockfish 17.1")]);
    let path = prepare_single(&harness, "shortcut.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    draw(&mut visual);
    // Move list focus: Ctrl+T opens a start tab.
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    // Start page focus: Ctrl+digit switches tabs, Ctrl+N starts a game.
    let file_position = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .position(|tab| tab.id() == file_id)
            .expect("file position")
            + 1
    });
    let shortcut = format!("ctrl-{file_position}");
    visual.simulate_keystrokes(&shortcut);
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(file_id));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let game_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("game")
    });
    assert_ne!(game_id, file_id);
    // Board focus: click the board, then Ctrl+T opens a start tab.
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    visual.simulate_click(board.center(), Modifiers::none());
    pump_ui(&mut visual);
    let list_focus = root.read_with(cx, |ws, cx| {
        ws.active
            .view
            .as_ref()
            .map(|(_, view)| view.read(cx).focus_handle(cx))
            .expect("view focus")
    });
    let focused = handle
        .update(&mut visual, |_, window, cx| window.focused(cx))
        .expect("window");
    assert_ne!(focused, Some(list_focus));
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    // Analysis line focus: Ctrl+digit activates the file tab.
    let shortcut = format!("ctrl-{file_position}");
    visual.simulate_keystrokes(&shortcut);
    settle(&mut visual, &harness);
    set_ready_analysis_line(&harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.refresh_analysis(file_id, cx);
    });
    draw(&mut visual);
    let token_id: &'static str = Box::leak(
        format!(
            "analysis-token-{}-0-1",
            stable_engine_id(Path::new("/engines/stockfish"))
        )
        .into_boxed_str(),
    );
    let token = visual.debug_bounds(token_id).expect("token");
    visual.simulate_click(token.center(), Modifiers::none());
    pump_ui(&mut visual);
    let line_focused = handle
        .update(&mut visual, |ws, window, cx| {
            ws.active
                .analysis
                .as_ref()
                .is_some_and(|analysis| analysis.view.read(cx).line_focused(window, cx))
        })
        .expect("window");
    assert!(line_focused);
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    // Comment focus: Ctrl+S saves the finished comment from inside the text field.
    let shortcut = format!("ctrl-{file_position}");
    visual.simulate_keystrokes(&shortcut);
    settle(&mut visual, &harness);
    draw(&mut visual);
    open_comment_and_type(&mut visual, "fokus");
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, file_id).contains("fokus"));
    // Start page focus: Ctrl+N opens a game directly.
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::NewGame)
        )
    }));
}
