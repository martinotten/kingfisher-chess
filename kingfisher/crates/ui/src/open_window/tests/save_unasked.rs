//! Saving without being asked.

use super::*;

#[gpui::test]
async fn auto_save_writes_after_debounce(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "auto.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let before = harness.fs.text(&path).unwrap();
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_ne!(harness.fs.text(&path).unwrap(), before);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(!tree.contains("•"), "{tree}");
    assert!(!tree.contains("unsaved"), "{tree}");
}

#[gpui::test]
async fn auto_save_setting_can_be_disabled_and_enabled_again(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autosetting.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-auto-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("false")
    );
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.saving.auto_save_setting.enabled));
    let before = harness.fs.text(&path).unwrap();
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(2000));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    settle(&mut visual, &harness);
    assert_eq!(harness.fs.text(&path).unwrap(), before);
    click_debug(&mut visual, "toolbar-auto-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("true")
    );
}

#[gpui::test]
async fn auto_save_conflict_shows_a_dialog_and_write_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autoconflict.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, &format!("{PGN_GAME}\n{PGN_ONE}"));
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-overwrite");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let written = harness.fs.text(&path).unwrap();
    assert!(written.contains("Garry") && written.contains("Alice"));
    clear_problems(&handle, &mut visual);
    harness.fs.fail_save_write(true);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("Could not write"))
    }));
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn auto_save_job_panic_clears_saving_and_pauses_retries(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "auto-panic.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.jobs.drop_next_job();
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.saving.any_saving()));
    assert!(root.read_with(cx, |ws, _| {
        ws.saving.auto_savers.values().all(|auto| auto.is_paused())
    }));
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn auto_save_skip_missing_and_decision_branches_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autobranches.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.set_auto_save(true, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.set_auto_save(false, cx);
        ws.schedule_auto_save(file_id, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| ws.set_auto_save(true, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);

    // A tab with a manual save in flight is skipped by the auto-save tick.
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let request = ws.build_in_place_request(file_id).expect("request");
        ws.start_manual_save(
            crate::open_window::SaveTask {
                tab_id: file_id,
                request,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        );
    });
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    assert_eq!(harness.jobs.pending(), 1);
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);

    // Removing the tab's auto-saver after a successful job takes the missing-saver branch.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.saving.auto_savers.remove(&file_id);
        ws.saving.auto_inflight.remove(&file_id);
        ws.schedule_auto_save(file_id, cx);
    });
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    workspace_click(&handle, &mut visual, move |ws, _| {
        ws.saving.auto_savers.remove(&file_id);
    });
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.saving.any_saving())
    );

    // A dropped auto-save job with the saver already gone also releases saving.
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1100));
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    workspace_click(&handle, &mut visual, move |ws, _| {
        ws.saving.auto_savers.remove(&file_id);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.saving.any_saving())
    );
    clear_problems(&handle, &mut visual);

    // A due auto-save whose tab is no longer a file builds no request.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.tabs
            .replace_content(
                file_id,
                kingfisher_app::arrange_tabs::TabContent::game(
                    kingfisher_app::edit_game::EditedGame::new(),
                ),
            )
            .ok();
        ws.schedule_auto_save(file_id, cx);
    });
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    assert_eq!(harness.jobs.pending(), 0);

    // A due auto-save whose tab is no longer a file reports its decision failure.
    let replacement = kingfisher_app::edit_game::EditedGame::from_opened(
        kingfisher_app::open_game::open_file(harness.fs.as_ref(), &path)
            .expect("file")
            .open_game(0)
            .expect("game"),
    );
    workspace_click(&handle, &mut visual, move |ws, cx| {
        drop(ws.tabs.replace_content(
            file_id,
            kingfisher_app::arrange_tabs::TabContent::game(replacement),
        ));
        ws.sync_tabs(cx);
        ws.schedule_auto_save(file_id, cx);
    });
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    workspace_click(&handle, &mut visual, move |ws, _| {
        ws.tabs
            .replace_content(
                file_id,
                kingfisher_app::arrange_tabs::TabContent::game(
                    kingfisher_app::edit_game::EditedGame::new(),
                ),
            )
            .ok();
    });
    harness.fs.put(&path, PGN_TWO);
    let pending = harness.jobs.pending();
    if pending > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| !ws.problems.is_empty())
    );
}
