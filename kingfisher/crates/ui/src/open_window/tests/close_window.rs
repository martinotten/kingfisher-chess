//! Closing tabs and the window without losing anything.

use super::*;

#[gpui::test]
async fn closing_unsaved_tab_can_cancel_or_discard_once(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "close.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_some()));
    let before = harness.fs.text(&path).unwrap();
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "dialog-choice-discard");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert_eq!(harness.fs.text(&path).unwrap(), before);
}

#[gpui::test]
async fn closing_unsaved_file_or_new_tab_saves_then_closes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "close-save.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let saved_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(saved_id).is_none()));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    edit_active_tag(&handle, &mut visual);
    advance_ui(&mut visual);
    let new_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .tab(new_id)
            .is_some_and(|t| t.content().is_unsaved())
    }));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let destination = harness.path("closed-new.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    click_debug(&mut visual, "dialog-choice-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(new_id).is_none()));
    assert!(harness.fs.is_file(&destination));
    let _ = path;
}

#[gpui::test]
async fn close_while_saving_waits_and_then_closes_the_written_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "pending-save.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    visual.simulate_keystrokes("ctrl-w");
    pump_ui(&mut visual);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_some()));
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert!(!harness.fs.text(&path).unwrap().is_empty());
}

#[gpui::test]
async fn quitting_asks_once_and_handles_save_discard_cancel_and_pending_saves(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "quit.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    // Window close asks and can be cancelled.
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    // Saving in flight defers quit until the save finishes, then flushes the session.
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    assert!(!cx.windows().is_empty());
    harness.jobs.run_one();
    pump_ui(&mut visual);
    // The save succeeded; quit now flushes the session in another job.
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
    assert!(harness.fs.session().is_some());
    let _ = handle;
}

#[gpui::test]
async fn quit_discard_all_closes_changed_tabs_and_flushes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "discard.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-discard_all");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn quit_save_all_writes_each_changed_file_then_closes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "saveall.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-save_all");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    // Either a second save or the quit flush is queued next.
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        settle(&mut visual, &harness);
    }
    assert_eq!(cx.windows().len(), 0);
    assert!(harness.fs.text(&path).unwrap().contains("e4"));
}

#[gpui::test]
async fn quit_flush_failure_keeps_window_open_and_retries(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "flushfail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);
    harness.fs.fail_session_write(true);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-discard_all");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    assert_eq!(cx.windows().len(), 1);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("not be saved") || tree.contains("nicht gespeichert"));
    assert!(tree.contains("Quit anyway"));
    assert!(tree.contains("Try again"));
    harness.fs.fail_session_write(false);
    click_debug(&mut visual, "dialog-choice-retry");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn keyboard_quit_and_empty_shortcuts_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    // Number beyond the tab count does nothing.
    visual.simulate_keystrokes("ctrl-9");
    settle(&mut visual, &harness);
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        1
    );
    // Reopen with no closed tabs is safe.
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    // Plain modifiers not handled by the workspace fall through.
    visual.simulate_keystrokes("ctrl-z");
    settle(&mut visual, &harness);
    // Ctrl+Q on a clean window flushes and closes.
    visual.simulate_keystrokes("ctrl-q");
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn session_write_failure_can_be_cancelled_or_quit_anyway(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "quit-cancel.pgn");
    let (_handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    harness.fs.fail_session_write(true);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let told = a11y(&mut visual);
    let text = "The session could not be saved. The system refused it. Your open tabs";
    assert!(told.contains(text), "{told}");
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 1);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-quit_anyway");
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn closing_waits_for_the_ordered_recent_snapshot(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let path = harness.path("closing-recent.pgn");
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.recent.remember(&path);
        ws.persist_recent_snapshot(cx);
        ws.begin_quit(cx);
    });
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() >= 1);
    assert!(
        harness
            .choices
            .read(kingfisher_app::open_game::RECENT_KEY)
            .is_none()
    );
    assert_eq!(cx.windows().len(), 1);
    settle(&mut visual, &harness);
    let stored = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .expect("recent written");
    assert!(stored.contains("closing-recent.pgn"), "{stored}");
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn failed_setting_is_reported_and_retried_once_on_close(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::allowing());
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(
            Arc::clone(&store) as Arc<dyn ChoiceStore>,
            Launch::default(),
        ),
    )
    .await;
    settle(&mut visual, &harness);
    store.fail();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_auto_save_in_order(
            kingfisher_app::save_game::AutoSaveSetting { enabled: false },
            cx,
        );
    });
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    store.allow();
    workspace_click(&handle, &mut visual, |ws, cx| ws.begin_quit(cx));
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() >= 1);
    settle(&mut visual, &harness);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(
        store
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("false")
    );
}

#[gpui::test]
async fn closing_a_tab_waits_behind_a_rename_when_a_manual_save_is_also_queued(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let launch = Launch {
        paths: vec![alpha.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("file tab"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.handle_dialog_choice("save", cx);
    });
    workspace_click(&handle, &mut visual, |ws, cx| ws.save_active(false, cx));
    assert!(root.read_with(cx, |ws, _| {
        ws.saving
            .waiting_saves
            .iter()
            .any(|save| save.continuation == crate::open_window::SaveContinuation::CloseTab)
    }));
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let renamed = games.join("renamed.pgn");
    let original = harness.fs.bytes(&alpha).expect("original bytes");
    harness.fs.remove(&alpha);
    harness.fs.put_bytes(&renamed, &original);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        visual.run_until_parked();
    }
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert_ne!(
        harness.fs.bytes(&renamed).expect("saved new path"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&alpha).is_none());
}
