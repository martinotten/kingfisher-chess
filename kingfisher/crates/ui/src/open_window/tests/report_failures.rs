//! Failures are told and leave the window usable.

use super::*;

#[gpui::test]
async fn store_write_failures_are_reported_for_recent_autosave_and_engines(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::new());
    let path = prepare_single(&harness, "storefail.pgn");
    let launch = Launch {
        paths: vec![path],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&store) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("setting") || p.message.contains("Einstellung"))
    }));
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-auto-save");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    add_tab(&mut visual, &harness);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/x/e")])));
    press_install(&handle, &mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    // Saving the network permission reports store failures and dropped jobs.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::SetNetworkAllowed(false),
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::SetNetworkAllowed(true),
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    store.allow();
}

#[gpui::test]
async fn invalid_stored_choices_are_reset_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness
        .choices
        .write(kingfisher_app::open_game::RECENT_KEY, "\"broken\"")
        .expect("recent");
    harness
        .choices
        .write(kingfisher_app::save_game::AUTO_SAVE_KEY, "\"broken\"")
        .expect("autosave");
    harness
        .choices
        .write(
            kingfisher_app::remember_window::SIDEBAR_VISIBLE_KEY,
            "\"broken\"",
        )
        .expect("sidebar");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.len()) >= 3);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn panicking_or_dropped_jobs_release_saving_counts_and_report_typed_failures(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "job-fail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    clear_problems(&handle, &mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.jobs.drop_next_job();
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(!root.read_with(cx, |ws, _| ws.saving.any_saving()));
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn spawning_work_that_panics_still_calls_done_with_a_typed_failure(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let seen = Arc::new(Mutex::new(None));
    let target = Arc::clone(&seen);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.spawn_job(
            cx,
            || -> () { panic!("test job panic") },
            move |_, result, _| {
                *lock(&target) = Some(result);
            },
        );
    });
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        *lock(&seen),
        Some(Err(crate::open_window::JobFailure::Panicked))
    );
}

#[gpui::test]
async fn idle_window_does_not_wake_the_clock_and_timers_follow_deadlines(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let idle_calls = harness.clock.calls();
    visual.executor().advance_clock(Duration::from_secs(5));
    visual.run_until_parked();
    assert_eq!(harness.clock.calls(), idle_calls);

    let path = prepare_single(&harness, "deadline.pgn");
    let (handle2, mut visual2) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual2);
    settle(&mut visual2, &harness);
    let calls = harness.clock.calls();
    visual2.executor().advance_clock(Duration::from_millis(299));
    visual2.run_until_parked();
    assert_eq!(harness.clock.calls(), calls);
    harness.clock.advance(Duration::from_millis(300));
    visual2.executor().advance_clock(Duration::from_millis(1));
    visual2.run_until_parked();
    assert!(harness.clock.calls() > calls);
    assert_eq!(harness.jobs.pending(), 1);
    let before = harness.fs.text(&path).unwrap_or_default();
    settle(&mut visual2, &harness);
    assert_eq!(harness.fs.text(&path).unwrap_or_default(), before);
    harness.clock.advance(Duration::from_millis(700));
    visual2.executor().advance_clock(Duration::from_millis(700));
    visual2.run_until_parked();
    assert!(harness.jobs.pending() > 0);
    settle(&mut visual2, &harness);
    assert_ne!(harness.fs.text(&path).unwrap_or_default(), before);
    drop((handle, handle2, visual));
}

#[gpui::test]
async fn route_guards_cancel_prompts_and_empty_workspace_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "guards.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let start_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("start")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.save_active(false, cx);
        ws.save_active(true, cx);
        ws.reload_from_disk(start_id, crate::open_window::SaveContinuation::Manual, cx);
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: start_id,
                force_save_as: true,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        );
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: start_id,
                force_save_as: false,
                continuation: crate::open_window::SaveContinuation::QuitSave,
            },
            cx,
        );
        assert!(ws.tab_issue(start_id).is_none());
        ws.handle_dialog_choice("cancel", cx);
        ws.on_chooser_event(crate::open_game::ChooserEvent::Choose(vec![0]), cx);
        ws.start_active_analysis(start_id, cx);
    });
    open_empty_game(&mut visual, &harness, &handle);
    let game_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("game")
    });
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, |ws, cx| ws.save_active(false, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness
        .prompts
        .push_new_path(Err("save dialog broke".to_owned()));
    workspace_click(&handle, &mut visual, |ws, cx| ws.save_active(false, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("save dialog broke"))
    }));
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(game_id, crate::open_window::SaveContinuation::Manual, cx);
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: true,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        );
    });
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: true,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Err("again broke".to_owned()));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: true,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("again broke"))
    }));
    // Close both tabs to reach the empty workspace and inactive tab guards.
    workspace_click(&handle, &mut visual, |ws, cx| {
        let ids: Vec<_> = ws.tabs.tabs().iter().map(|tab| tab.id()).collect();
        for id in ids {
            ws.request_close_tab(id, Some(id), cx);
        }
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("No tab open") || tree.contains("Kein Tab"),
        "{tree}"
    );
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.save_active(false, cx);
        ws.reload_from_disk(start_id, crate::open_window::SaveContinuation::Manual, cx);
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: start_id,
                force_save_as: true,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        );
        ws.nudge_active_tab(-1, cx);
        ws.next_tab(cx);
        ws.previous_tab(cx);
        ws.activate_position(0, cx);
        ws.close_active_tab(cx);
        ws.reorder_tab(start_id, 9, cx);
        ws.refresh_active_view(cx);
        ws.request_close_tab(start_id, None, cx);
        ws.request_close_tab_again(start_id, cx);
        ws.start_active_analysis(start_id, cx);
        ws.activate_tab(start_id, cx);
        ws.continue_quit_saves(cx);
        ws.on_edit_event(
            start_id,
            crate::edit_game::EditGameEvent::ContentChanged,
            cx,
        );
        ws.on_edit_event(
            start_id,
            crate::edit_game::EditGameEvent::PositionChanged,
            cx,
        );
        ws.reload_active_game_view(cx);
        ws.focus_active(cx);
        ws.window_handle = None;
        ws.focus_active(cx);
        ws.show_loaded_game(start_id, cx);
    });
    settle(&mut visual, &harness);
    let dropped = gpui::ExternalPaths(vec![path.clone()].into_iter().collect());
    handle
        .update(&mut visual, |ws, window, cx| {
            ws.handle_drop(&dropped, window, cx)
        })
        .expect("window");
    settle(&mut visual, &harness);
    let title = workspace_click(&handle, &mut visual, move |ws, _| {
        crate::open_window::navigate_window::tab_display_name(ws, game_id, Language::English)
    });
    assert!(title.is_empty());
    workspace_click(&handle, &mut visual, |ws, cx| ws.reopen_closed_tab(cx));
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn reload_prompt_choice_and_close_flush_failures_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "reload-errors.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    let root = handle.root(cx).expect("root");
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(file_id, crate::open_window::SaveContinuation::Manual, cx)
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    harness.fs.remove(&path);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(file_id, crate::open_window::SaveContinuation::Manual, cx)
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    harness.fs.put(&path, PGN_ONE);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(file_id, crate::open_window::SaveContinuation::Manual, cx);
        drop(ws.tabs.close_discard(file_id));
    });
    settle(&mut visual, &harness);
    // Prompt cancel and failure for Save-as continuation.
    let opened = kingfisher_app::open_game::open_file(harness.fs.as_ref(), &path)
        .expect("file")
        .open_game(0)
        .expect("game");
    let file_id2 = workspace_click(&handle, &mut visual, move |ws, cx| {
        let _ = ws.open_loaded_game(opened, cx);
        ws.tabs.active().expect("tab")
    });
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: file_id2,
                force_save_as: true,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Err("path broken".to_owned()));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: file_id2,
                force_save_as: true,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("path broken"))
    }));
    clear_problems(&handle, &mut visual);
    // Unknown save dialog choice aborts safely.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let request = ws.build_in_place_request(file_id2).expect("request");
        let question = crate::open_window::SaveQuestion {
            tab_id: file_id2,
            request,
            continuation: crate::open_window::SaveContinuation::Manual,
            error: kingfisher_app::save_game::SaveGameError::ReadOnly(path),
        };
        ws.handle_save_choice(question, "unknown-choice", cx);
    });
    // Dropped job while saving for quit clears quit saves.
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.dialogs.quit_running = true;
        ws.dialogs.quit_queue.push_back(file_id2);
        let request = ws.build_in_place_request(file_id2).expect("request");
        ws.start_manual_save(
            crate::open_window::SaveTask {
                tab_id: file_id2,
                request,
                continuation: crate::open_window::SaveContinuation::QuitSave,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.dialogs.quit_running));
    // Quit flush job failure offers the session dialog.
    harness.jobs.drop_next_job();
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    // Quit-save loop skips closed, clean and pending tabs without flushing while saving.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let pending_id = ws
            .tabs
            .open_new(kingfisher_app::arrange_tabs::TabContent::pending(
                kingfisher_app::arrange_tabs::PendingGame {
                    pgn: "1. e4 *".to_owned(),
                    origin: kingfisher_app::edit_game::GameOrigin::New,
                    orientation: Default::default(),
                    selected: Vec::new(),
                    unsaved: true,
                    select_end: false,
                    issue: None,
                },
            ));
        let clean_id = ws.tabs.active().expect("pending");
        ws.saving.begin_saving(file_id2);
        ws.dialogs.quit_running = true;
        ws.dialogs.quit_queue = [file_id, clean_id, pending_id].into_iter().collect();
        ws.continue_quit_saves(cx);
        assert!(!ws.dialogs.quit_running);
        ws.saving.finish_saving(file_id2);
        let _ = ws.tab_issue(pending_id);
        ws.tabs.close_discard(pending_id).ok();
        ws.tabs.close_discard(clean_id).ok();
        let _ = ws.tab_issue(pending_id);
        let start_id = ws
            .tabs
            .tabs()
            .iter()
            .find(|tab| {
                matches!(
                    tab.content(),
                    kingfisher_app::arrange_tabs::TabContent::Start
                )
            })
            .map(|tab| tab.id())
            .expect("start tab");
        ws.activate_tab(start_id, cx);
    });
    settle(&mut visual, &harness);
    // Close-tab save prompt cancel and error; pending issue for a restored tab.
    open_empty_game(&mut visual, &harness, &handle);
    let game_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("game")
    });
    edit_active_tag(&handle, &mut visual);
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: false,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness
        .prompts
        .push_new_path(Err("close dialog broke".to_owned()));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            crate::open_window::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: false,
                continuation: crate::open_window::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("close dialog broke"))
    }));
    clear_problems(&handle, &mut visual);
    // Pending closes: missing tab skip, dialog blocks further draining.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.dialogs.pending_closes.clear();
        ws.dialogs
            .pending_closes
            .push_back(crate::open_window::PendingClose::Tab(game_id));
        ws.drain_pending_closes(cx);
        assert!(ws.dialogs.dialog.is_some());
        ws.hide_decision_dialog(cx);
        ws.dialogs
            .pending_closes
            .push_back(crate::open_window::PendingClose::Tab(game_id));
        ws.dialogs
            .pending_closes
            .push_back(crate::open_window::PendingClose::Tab(game_id));
        ws.dialogs
            .push_pending_close(crate::open_window::PendingClose::Tab(game_id));
    });
    // Quit flush with no window handle still completes without removing a window.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.window_handle = None;
        ws.begin_quit(cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
async fn activation_and_check_job_failures_are_reported_and_stale_results_are_ignored(
    cx: &mut TestAppContext,
) {
    // Fresh file open: drop the check job after opening the game.
    let harness = Harness::new();
    let path = prepare_single(&harness, "checks.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let dropped = gpui::ExternalPaths([path].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    harness.jobs.run_one();
    visual.run_until_parked();
    harness.jobs.drop_next_job();
    harness.jobs.run_one();
    visual.run_until_parked();
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    // Stale check result after the tab was closed does not crash.
    clear_problems(&handle, &mut visual);
    let path2 = prepare_single(&harness, "checks-stale.pgn");
    let dropped = gpui::ExternalPaths([path2].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    harness.jobs.run_one();
    visual.run_until_parked();
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let active = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("active")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.tabs.close_discard(active).ok();
        ws.sync_tabs(cx);
    });
    settle(&mut visual, &harness);

    // Restore active pending tab, then drop its activation job.
    let harness = Harness::new();
    let path3 = prepare_single(&harness, "activation.pgn");
    let (h1, mut v1) = open_file_workspace(cx, &harness, path3).await;
    let bytes = session_bytes(&harness, &h1, &mut v1);
    assert!(!bytes.is_empty());
    let restarted = harness.restarted();
    let (h2, mut v2) = open_workspace(cx, restarted.services()).await;
    restarted.jobs.run_one();
    restarted.jobs.drop_next_job();
    v2.run_until_parked();
    settle(&mut v2, &restarted);
    assert!(h2.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));

    // Restore again and close the pending tab before activation completes.
    let restarted = harness.restarted();
    let (_h3, mut v3) = open_workspace(cx, restarted.services()).await;
    restarted.jobs.run_one();
    v3.run_until_parked();
    let pending_id = workspace_click(&_h3, &mut v3, |ws, _| ws.tabs.active().expect("pending"));
    workspace_click(&_h3, &mut v3, move |ws, cx| {
        ws.refresh_active_view(cx);
        ws.activating.clear();
        ws.refresh_active_view(cx);
        ws.tabs.close_discard(pending_id).ok();
        ws.sync_tabs(cx);
    });
    restarted.jobs.run_one();
    settle(&mut v3, &restarted);
    // Restore and switch to the start tab before the pending activation completes.
    let restarted = harness.restarted();
    let (_h4, mut v4) = open_workspace(cx, restarted.services()).await;
    restarted.jobs.run_one();
    v4.run_until_parked();
    let pending_id = workspace_click(&_h4, &mut v4, |ws, _| ws.tabs.active().expect("pending"));
    let start_id = workspace_click(&_h4, &mut v4, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .find(|id| *id != pending_id)
            .expect("start")
    });
    workspace_click(&_h4, &mut v4, move |ws, cx| ws.activate_tab(start_id, cx));
    restarted.jobs.run_one();
    settle(&mut v4, &restarted);
}

#[test]
fn startup_prompt_analysis_and_storage_problems_are_readable() {
    use crate::open_window::StartupProblem;
    use crate::open_window::report_problems::{
        choice_problem, job_failure_problem, prompt_problem, save_io_problem, store_reset_problem,
        store_write_problem,
    };
    use kingfisher_app::save_game::SaveGameError;
    let language = Language::English;
    let startup = [
        StartupProblem::ChoiceStoreUnavailable,
        StartupProblem::ChoiceFileMoved(PathBuf::from("b")),
        StartupProblem::ChoiceNewerFormat(2),
        StartupProblem::DataFolderUnavailable(PathBuf::from("/x")),
        StartupProblem::ChosenFolderUnavailable(PathBuf::from("/y")),
    ];
    for problem in startup {
        assert_problem(&choice_problem(language, &problem));
    }
    assert_problem(&prompt_problem(
        language,
        &PromptError::new("dialog failed"),
    ));
    let io_save = SaveGameError::Io {
        path: PathBuf::from("/x"),
        source: std::io::Error::other("x"),
    };
    assert_problem(&save_io_problem(language, &io_save));
    assert_problem(&store_write_problem(language, &StoreError::ReadOnly));
    assert_problem(&store_reset_problem(language, "name"));
    assert_problem(&job_failure_problem(
        language,
        crate::open_window::JobFailure::Panicked,
    ));
    assert_problem(&job_failure_problem(
        language,
        crate::open_window::JobFailure::Cancelled,
    ));
}

struct OnlyPrompts;

impl PromptPaths for OnlyPrompts {
    fn prompt_for_paths(
        &self,
        _cx: &App,
        _title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<Vec<PathBuf>>, PromptError>> {
        Box::pin(async { Ok(None) })
    }

    fn prompt_for_new_path(
        &self,
        _cx: &App,
        _prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        Box::pin(async { Ok(None) })
    }
}

struct OnlyProbe;

impl ProbeEngine for OnlyProbe {
    fn probe(&self, binary: &EngineBinary, _cancel: Cancel) -> Result<String, EngineError> {
        if binary.path == Path::new("/bad") {
            Err(EngineError::NotAnEngine)
        } else {
            Ok("Probe Name".to_owned())
        }
    }
}

#[gpui::test]
async fn default_prompt_folder_and_probe_describe_press_are_safe(_cx: &mut TestAppContext) {
    let cx = _cx;
    let prompts = OnlyPrompts;
    let future = cx.update(|cx| prompts.prompt_for_folder(cx, "Choose", Path::new("/tmp")));
    assert_eq!(future.await.expect("folder"), None);
    let probe = OnlyProbe;
    let description = probe
        .describe(&EngineBinary::new("/good"), Cancel::new())
        .expect("description");
    assert_eq!(description.name, "Probe Name");
    assert!(description.options.is_empty());
    assert!(matches!(
        probe.describe(&EngineBinary::new("/bad"), Cancel::new()),
        Err(EngineError::NotAnEngine)
    ));
    probe
        .press_option(&EngineBinary::new("/good"), "Clear", Cancel::new())
        .expect("press");
}

#[gpui::test]
async fn ordered_setting_saves_keep_the_newest_waiting_value(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_auto_save_in_order(
            kingfisher_app::save_game::AutoSaveSetting { enabled: false },
            cx,
        );
        ws.save_auto_save_in_order(
            kingfisher_app::save_game::AutoSaveSetting { enabled: true },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("true")
    );
    let first = kingfisher_app::remember_window::WindowPlacement {
        x: 10.0,
        y: 20.0,
        width: 800.0,
        height: 600.0,
        maximized: false,
    };
    let second = kingfisher_app::remember_window::WindowPlacement {
        x: 30.0,
        y: 40.0,
        width: 1000.0,
        height: 700.0,
        maximized: true,
    };
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_placement_in_order(first, cx);
        ws.save_placement_in_order(second, cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        kingfisher_app::remember_window::load(harness.choices.as_ref()).0,
        Some(second)
    );
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.toggle_sidebar(cx);
        ws.toggle_sidebar(cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::remember_window::SIDEBAR_VISIBLE_KEY)
            .as_deref(),
        Some("true")
    );
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.install_flow
            .engines_mut()
            .add(EngineBinary::new("/engines/a"), "A")
            .expect("first engine");
        ws.persist_engines(cx);
        ws.install_flow
            .engines_mut()
            .add(EngineBinary::new("/engines/b"), "B")
            .expect("second engine");
        ws.persist_engines(cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        InstalledEngines::load(harness.choices.as_ref())
            .0
            .entries()
            .len(),
        2
    );
}

#[test]
fn a_full_disk_is_named_with_what_helps() {
    use std::io::ErrorKind;

    use kingfisher_app::save_game::SaveGameError;
    let saved = |kind: ErrorKind| {
        let error = SaveGameError::Io {
            path: PathBuf::from("/x.pgn"),
            source: kind.into(),
        };
        crate::open_window::report_problems::save_io_problem(Language::English, &error)
    };
    for kind in [ErrorKind::StorageFull, ErrorKind::QuotaExceeded] {
        let problem = saved(kind);
        assert!(problem.message.contains("disk is full. /x.pgn keeps"));
        assert!(problem.action.contains("Free some space"));
    }
    let other = saved(ErrorKind::PermissionDenied);
    assert!(other.message.contains("Could not write /x.pgn"));
    // A conflict found while saving unasked is told in the same words as in its dialog.
    let conflict = SaveGameError::ReadOnly(PathBuf::from("/x.pgn"));
    let told = crate::open_window::report_problems::save_io_problem(Language::German, &conflict);
    assert!(told.message.contains("schreibgeschützt"), "{told:?}");
}
