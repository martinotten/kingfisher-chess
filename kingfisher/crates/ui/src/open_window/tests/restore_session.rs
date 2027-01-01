//! The tabs of the last session after a restart.

use super::*;

#[gpui::test]
async fn session_restores_tabs_selection_and_unsaved_work_after_restart(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "restore.pgn");
    let bytes = session_after_edit(cx, &harness, &path).await;
    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    let titles = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(titles.len() >= 3);
    let active_file = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().is_some_and(|tab| {
            matches!(
                tab.title(),
                kingfisher_app::arrange_tabs::TabTitle::File { .. }
            )
        })
    });
    assert!(active_file);
    let restored = root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| {
                (
                    game.selected_path(),
                    game.is_unsaved(),
                    game.cached_pgn().as_str().contains("$3")
                        || game.cached_pgn().as_str().contains("!!"),
                )
            })
    });
    let (selected, unsaved, marked) = restored.expect("materialised game");
    assert_eq!(selected, vec![0]);
    assert!(unsaved);
    assert!(marked);
    assert!(!bytes.is_empty());
}

#[gpui::test]
async fn damaged_session_is_backed_up_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(b"not a session");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let backups = harness.fs.backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].1, b"not a session");
    let root = handle.root(cx).expect("root");
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 1);
    let problems = root.read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("tabs.json.unreadable"))
    );
}

#[gpui::test]
async fn newer_session_is_backed_up_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(br#"{"version":99,"tabs":[]}"#);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let backups = harness.fs.backups();
    assert_eq!(backups.len(), 1);
    assert!(backups[0].0.to_string_lossy().contains("newer-v99"));
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems.iter().any(|p| p.message.contains("99"))
    }));
}

#[gpui::test]
async fn damaged_session_backup_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(b"not a session");
    harness.fs.fail_backup(true);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let problems = _handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("session") || p.message.contains("Sitzung"))
    );
}

#[gpui::test]
async fn unreadable_file_metadata_reports_a_file_issue(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "meta.pgn");
    let bytes = session_after_edit(cx, &harness, &path).await;
    assert!(!bytes.is_empty());
    harness.fs.fail_meta(true);
    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let message = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .map(|p| p.message.clone())
            .collect::<Vec<_>>()
            .join(" ")
    });
    assert!(message.contains("cannot be read") || message.contains("gelesen"));
}

#[gpui::test]
async fn session_write_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.fail_session_read(true);
    let path = prepare_single(&harness, "writefail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.iter().any(|p| {
        p.message.contains("could not be restored") || p.message.contains("session")
    })));
    clear_problems(&handle, &mut visual);
    harness.fs.fail_session_read(false);
    harness.fs.fail_session_write(true);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(400));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("could not be saved"))
    }));
}

#[gpui::test]
async fn restore_reports_file_problems_and_missing_files_for_pending_tabs(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "missing-later.pgn");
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
    session_bytes(&harness, &handle, &mut visual);
    harness.fs.remove(&path);
    let restarted = harness.restarted();
    let (handle2, mut visual2) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
    let root2 = handle2.root(cx).expect("root2");
    assert!(root2.read_with(cx, |ws, _| ws.problems.iter().any(
        |p| p.message.contains("missing")
            || p.message.contains("fehlt")
            || p.message.contains("tabs.json")
    )));
    let len = root2.read_with(cx, |ws, _| ws.tabs.len());
    assert!(len >= 2);
    // Close decision for the missing file asks once with save/discard/cancel.
    workspace_click(&handle2, &mut visual2, |ws, cx| {
        if let Some(id) = ws.tabs.active() {
            ws.request_close_tab(id, Some(id), cx);
        }
    });
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual2);
    assert!(tree.contains("Discard") || tree.contains("Verwerfen"));
    visual2.simulate_keystrokes("escape");
    settle(&mut visual2, &restarted);
}

#[cfg(unix)]
#[gpui::test]
async fn session_serialization_failure_is_reported_on_tick_and_quit(cx: &mut TestAppContext) {
    use std::os::unix::ffi::OsStringExt;

    let harness = Harness::new();
    let bad = harness
        .dir
        .join(std::ffi::OsString::from_vec(b"bad\0name.pgn".to_vec()));
    harness.fs.put(&bad, PGN_ONE);
    harness.prompts.push_paths(Ok(Some(vec![bad.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(400));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_session(cx));
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("could not be saved"))
    }));
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-quit_anyway");
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn restore_and_session_job_failures_keep_the_window_usable(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.jobs.drop_next_job();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    // Before the failed restore job finishes, scheduling a session is a no-op.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.schedule_session(cx);
        ws.tick_session(cx);
    });
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.dialogs.flush_after_quit = true;
        ws.schedule_session(cx);
        ws.tick_session(cx);
        ws.dialogs.flush_after_quit = false;
    });

    let harness = Harness::new();
    let path = prepare_single(&harness, "session-fail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(400));
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_session(cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[test]
fn file_issues_restore_and_notices_have_readable_problems() {
    use crate::open_window::report_problems::{
        issue_problem, restore_notice_problem, restore_problem, restore_report_problem,
        session_write_problem,
    };
    use kingfisher_app::locate_game::TabIssue;
    use kingfisher_app::restore_session::{RestoreNotice, RestoreSessionError, TabReport};
    let language = Language::English;
    let issues = [
        TabIssue::FileChanged {
            path: PathBuf::from("/a"),
        },
        TabIssue::FileMissing {
            path: PathBuf::from("/b"),
        },
        TabIssue::FileUnreadable {
            path: PathBuf::from("/c"),
        },
    ];
    for issue in &issues {
        assert_problem(&issue_problem(language, issue));
        let spec = crate::save_game::close_tab_spec(language, "tab", Some(issue));
        assert!(!spec.message.is_empty());
        let report = TabReport {
            index: 0,
            title: kingfisher_app::arrange_tabs::TabTitle::NewGame,
            issue: issue.clone(),
        };
        assert_problem(&restore_report_problem(language, &report));
    }
    let notices = [
        RestoreNotice::Unreadable {
            backup: PathBuf::from("tabs.json.unreadable-1"),
        },
        RestoreNotice::NewerVersion {
            version: 9,
            backup: PathBuf::from("tabs.json.newer-v9"),
        },
    ];
    for notice in &notices {
        assert_problem(&restore_notice_problem(language, notice));
    }
    let error = RestoreSessionError::Io {
        path: PathBuf::from("tabs.json"),
        source: std::io::Error::other("x"),
    };
    assert_problem(&restore_problem(language, &error));
    assert_problem(&session_write_problem(language, &error));
}
