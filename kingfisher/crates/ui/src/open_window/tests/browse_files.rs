//! The page of files and what it does to open tabs.

use super::*;

#[gpui::test]
async fn files_page_creates_renames_removes_chooses_folder_and_opens_files(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("beta.pgn", "beta", FileKind::Game, Vec::new()),
        test_entry("openings", "openings", FileKind::Folder, Vec::new()),
    ]);
    let beta_path = harness.dir.join("games").join("beta.pgn");
    harness.fs.put(&beta_path, PGN_ONE);
    harness
        .fs
        .put(&harness.dir.join("other").join("beta.pgn"), PGN_ONE);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    assert!(visual.debug_bounds("file-row-0").is_some());
    assert!(visual.debug_bounds("file-row-2").is_some());
    // Create a file with the dialog and real clicks.
    click_debug(&mut visual, "files-create-file");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_input("study");
    visual.run_until_parked();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-dialog").is_none());
    assert!(
        harness
            .shelf
            .list()
            .expect("entries")
            .iter()
            .any(|entry| entry.name == "study")
    );
    // Invalid names and failed jobs surface as problems without changing the tree.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::CreateFile {
                parent: EntryPath::root(),
                name: String::new(),
                kind: FileKind::Game,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: String::new(),
                folder: false,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "files-refresh");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-failure").is_some());
    clear_problems(&handle, &mut visual);
    click_debug(&mut visual, "files-retry");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    // Rename alpha (sorted rows place the folder first, then alpha).
    click_debug(&mut visual, "file-row-1");
    click_debug(&mut visual, "files-rename");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("renamed");
    visual.run_until_parked();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let names: Vec<String> = harness
        .shelf
        .list()
        .expect("entries")
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(names.contains(&"renamed".to_owned()), "{names:?}");
    // Remove renamed after confirming the question.
    let sorted = |name: &str| {
        let mut entries = harness.shelf.list().expect("entries");
        entries.sort_by(|left, right| {
            let left_folder = left.kind == FileKind::Folder;
            let right_folder = right.kind == FileKind::Folder;
            right_folder
                .cmp(&left_folder)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
                .then_with(|| left.name.cmp(&right.name))
        });
        entries
            .iter()
            .position(|entry| entry.name == name)
            .expect("sorted entry")
    };
    let target_index = sorted("renamed");
    click_debug(&mut visual, &format!("file-row-{target_index}"));
    click_debug(&mut visual, "files-delete");
    draw(&mut visual);
    assert!(visual.debug_bounds("files-dialog-question").is_some());
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !harness
            .shelf
            .list()
            .expect("entries")
            .iter()
            .any(|entry| entry.name == "renamed")
    );
    // Choose another folder; a rejected folder reports a problem first.
    harness
        .opener
        .set_error(Some(BrowseError::PermissionDenied));
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("other"))));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    harness.opener.set_error(None);
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("other"))));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        harness.opener.roots.lock().expect("roots").last(),
        Some(&harness.dir.join("other"))
    );
    assert_eq!(
        kingfisher_app::browse_files::load_root(harness.choices.as_ref()).0,
        Some(harness.dir.join("other"))
    );
    // A list failure shows the failure notice; retry recovers.
    harness.shelf.set_list_error(Some(BrowseError::NotFound));
    click_debug(&mut visual, "files-refresh");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-failure").is_some());
    harness.shelf.set_list_error(None);
    click_debug(&mut visual, "files-retry");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-failure").is_none());
    // Prompt errors and cancelled dialogs are reported safely.
    clear_problems(&handle, &mut visual);
    harness.prompts.push_folder(Err("no chooser".to_owned()));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    clear_problems(&handle, &mut visual);
    // External changes are listed again when the window becomes active.
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("beta.pgn", "beta", FileKind::Game, Vec::new()),
        test_entry("external.pgn", "external", FileKind::Game, Vec::new()),
    ]);
    handle
        .update(&mut visual, |ws, window, cx| {
            window.activate_window();
            ws.window_activation_changed(window, cx);
        })
        .expect("activation");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let visible_rows = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, cx| ws.browse_view.read(cx).row_count());
    assert_eq!(visible_rows, 3);
    assert!(a11y(&mut visual).contains("external"));
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("beta.pgn", "beta", FileKind::Game, Vec::new()),
    ]);
    click_debug(&mut visual, "files-refresh");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    // Open beta by Enter: it switches to Board and loads a game tab.
    let beta_index = sorted("beta");
    click_debug(&mut visual, &format!("file-row-{beta_index}"));
    visual.run_until_parked();
    draw(&mut visual);
    // Open the selected beta file through its row shortcut route.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::OpenFile {
                path: kingfisher_app::browse_files::EntryPath::from_path(PathBuf::from("beta.pgn"))
                    .expect("path"),
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.page() == crate::open_window::Page::Board));
}

#[gpui::test]
async fn files_page_covers_folder_creation_cancel_and_job_failures(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("openings", "openings", FileKind::Folder, Vec::new()),
    ]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    // Create a folder through the dialog.
    click_debug(&mut visual, "files-create-dir");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_input("archive");
    visual.run_until_parked();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(
        harness
            .shelf
            .list()
            .expect("entries")
            .iter()
            .any(|entry| entry.name == "archive")
    );
    // Cancelled folder prompt leaves the root unchanged.
    let roots_before = harness.opener.roots.lock().expect("roots").len();
    harness.prompts.push_folder(Ok(None));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        harness.opener.roots.lock().expect("roots").len(),
        roots_before
    );
    // A dropped opener job reports a problem.
    clear_problems(&handle, &mut visual);
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("other"))));
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    // A dropped create job reports a problem and keeps the dialog open.
    draw(&mut visual);
    click_debug(&mut visual, "files-create-file");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_input("dropped");
    visual.run_until_parked();
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    // A dropped rename job reports a problem.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn folder_rename_updates_open_tab_recent_and_in_flight_auto_save(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let beta = games.join("books").join("beta.pgn");
    harness.fs.put(&beta, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "books",
        "books",
        FileKind::Folder,
        vec![test_entry(
            "books/beta.pgn",
            "beta",
            FileKind::Game,
            Vec::new(),
        )],
    )]);
    let launch = Launch {
        paths: vec![beta.clone()],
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
    // Start a folder rename, then queue an auto-save request that still captures
    // the old path while the rename job runs first.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("books")).expect("path"),
                name: "library".to_owned(),
                folder: true,
            },
            cx,
        );
    });
    harness.clock.advance(Duration::from_millis(1200));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    assert!(harness.jobs.pending() >= 2);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let root = handle.root(cx).expect("root");
    let renamed = root.read_with(cx, |ws, _| {
        let tab = ws
            .tabs
            .tabs()
            .iter()
            .find(|tab| tab.content().as_game().is_some())
            .expect("game tab");
        tab.title()
    });
    assert_eq!(
        renamed,
        kingfisher_app::arrange_tabs::TabTitle::File {
            path: games.join("library/beta.pgn"),
            index: 0
        }
    );
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .filter_map(|tab| tab.content().as_game())
            .any(|game| game.is_unsaved())
    }));
    let old_path = games.join("books/beta.pgn");
    let new_path = games.join("library/beta.pgn");
    let bytes = harness.fs.bytes(&old_path).expect("old file");
    harness.fs.remove(&old_path);
    harness.fs.put_bytes(&new_path, &bytes);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    let (still_connected, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let connected = matches!(
            game.origin(),
            kingfisher_app::edit_game::GameOrigin::File(place)
                if place.path == games.join("library/beta.pgn")
        );
        (connected, game.is_unsaved())
    });
    assert!(still_connected);
    assert!(!unsaved);
    let recent = root.read_with(cx, |ws, _| {
        ws.recent
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(recent, vec![games.join("library/beta.pgn")]);
    assert_eq!(
        kingfisher_app::browse_files::load_root(harness.choices.as_ref()).0,
        None
    );
    let stored = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .unwrap_or_default();
    assert!(stored.contains("library"), "{stored}");
}

#[gpui::test]
async fn removing_a_file_marks_the_tab_immediately_and_drops_late_auto_save(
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
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Remove {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
            },
            cx,
        );
    });
    harness.clock.advance(Duration::from_millis(1200));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    assert!(harness.jobs.pending() >= 2);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let root = handle.root(cx).expect("root");
    let (issue, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        (game.file_issue().is_some(), game.is_unsaved())
    });
    assert!(issue);
    assert!(unsaved);
    harness.fs.remove(&alpha);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    let (issue, unsaved, recent_unavailable) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let recent_unavailable = ws
            .recent
            .entries
            .iter()
            .find(|entry| entry.path == alpha)
            .is_some_and(|entry| !entry.available);
        (
            game.file_issue().is_some(),
            game.is_unsaved(),
            recent_unavailable,
        )
    });
    assert!(issue);
    assert!(unsaved);
    assert!(recent_unavailable);
}

#[gpui::test]
async fn rename_waits_for_an_in_flight_save_and_then_follows_the_new_path(cx: &mut TestAppContext) {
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
    harness.clock.advance(Duration::from_millis(1200));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    let pending = harness.jobs.pending();
    assert!(pending >= 1);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    let root = handle.root(cx).expect("root");
    assert_eq!(harness.jobs.pending(), pending);
    assert!(root.read_with(cx, |ws, _| ws.files.next_change().is_some()));
    settle(&mut visual, &harness);
    let (path, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let path = match game.origin() {
            kingfisher_app::edit_game::GameOrigin::File(place) => Some(place.path.clone()),
            _ => None,
        };
        (path, game.is_unsaved())
    });
    assert_eq!(path, Some(games.join("renamed.pgn")));
    assert!(!unsaved);
}

#[gpui::test]
async fn folder_choice_save_failures_are_reported_and_retried(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::new());
    let other = harness.dir.join("other");
    let (handle, mut visual) =
        open_workspace(cx, harness.services_with(store.clone(), Launch::default())).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    harness.prompts.push_folder(Ok(Some(other.clone())));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert_eq!(
        root.read_with(cx, |ws, _| ws.files.root().to_path_buf()),
        other
    );
    store.allow();
    harness.prompts.push_folder(Ok(Some(other.clone())));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        kingfisher_app::browse_files::load_root(store.as_ref()).0,
        Some(other)
    );
}

#[gpui::test]
async fn files_refresh_and_folder_choices_drop_stale_results(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let other = harness.dir.join("other");
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("first"))));
    harness.prompts.push_folder(Ok(Some(other.clone())));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    draw(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::Refresh, cx);
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::Refresh, cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("file-row-0").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::ChooseFolder, cx);
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::ChooseFolder, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert_eq!(
        root.read_with(cx, |ws, _| ws.files.root().to_path_buf()),
        other
    );
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("stale"))));
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("final"))));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::ChooseFolder, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        root.read_with(cx, |ws, _| ws.files.root().to_path_buf()),
        harness.dir.join("final")
    );
}

#[gpui::test]
async fn dropped_file_operations_and_recent_writes_report_problems(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Remove {
                path: EntryPath::from_path(PathBuf::from("missing.pgn")).expect("path"),
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("missing.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Remove {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.persist_recent_snapshot(cx);
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn root_save_job_failure_reports_and_retries_the_waiting_root(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.files.request_root_save().expect("first root write");
        let job = ws.files.begin_folder();
        ws.files
            .finish_folder::<()>(job, Ok(Ok((PathBuf::from("/newroot"), ws.files.shelf()))))
            .expect("current")
            .expect("opened")
            .expect("root");
        assert!(ws.files.request_root_save().is_none());
        ws.files_folder_opened(cx);
        ws.finish_root_write(Err(crate::open_window::JobFailure::Cancelled), cx);
    });
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert_eq!(
        kingfisher_app::browse_files::load_root(harness.choices.as_ref()).0,
        Some(PathBuf::from("/newroot"))
    );
}

#[gpui::test]
async fn manual_save_during_a_file_rename_waits_and_writes_the_new_path(cx: &mut TestAppContext) {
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
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    assert_eq!(harness.jobs.pending(), 1);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_active(false, cx);
    });
    assert_eq!(harness.jobs.pending(), 1);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.saving.any_saving()));
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let renamed = games.join("renamed.pgn");
    let original = harness.fs.bytes(&alpha).expect("original bytes");
    harness.fs.remove(&alpha);
    harness.fs.put_bytes(&renamed, &original);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert_ne!(
        harness.fs.bytes(&renamed).expect("saved"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&alpha).is_none());
    let (path, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let path = match game.origin() {
            kingfisher_app::edit_game::GameOrigin::File(place) => Some(place.path.clone()),
            _ => None,
        };
        (path, game.is_unsaved())
    });
    assert_eq!(path, Some(renamed));
    assert!(!unsaved);
}

#[gpui::test]
async fn failed_rename_releases_a_waiting_save_on_the_old_path(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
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
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
        ws.save_active(false, cx);
    });
    assert_eq!(harness.jobs.pending(), 1);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    while harness.jobs.pending() > 0 {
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
    assert_ne!(
        harness.fs.bytes(&alpha).expect("saved old path"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&games.join("renamed.pgn")).is_none());
    let (path, unsaved) = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let path = match game.origin() {
            kingfisher_app::edit_game::GameOrigin::File(place) => Some(place.path.clone()),
            _ => None,
        };
        (path, game.is_unsaved())
    });
    assert_eq!(path, Some(alpha));
    assert!(!unsaved);
}

#[gpui::test]
async fn quitting_between_rename_and_save_waits_and_uses_the_new_path(cx: &mut TestAppContext) {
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
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
        ws.begin_quit(cx);
    });
    assert_eq!(harness.jobs.pending(), 1);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let renamed = games.join("renamed.pgn");
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .is_some_and(|game| {
                matches!(
                    game.origin(),
                    kingfisher_app::edit_game::GameOrigin::File(place)
                        if place.path == games.join("renamed.pgn")
                )
            })
    }));
    let original = harness.fs.bytes(&alpha).expect("original bytes");
    harness.fs.remove(&alpha);
    harness.fs.put_bytes(&renamed, &original);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.handle_dialog_choice("save_all", cx);
    });
    assert!(harness.jobs.pending() >= 1);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        visual.run_until_parked();
    }
    settle(&mut visual, &harness);
    assert_ne!(
        harness.fs.bytes(&renamed).expect("saved new path"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&alpha).is_none());
    assert_eq!(cx.windows().len(), 0);
}
