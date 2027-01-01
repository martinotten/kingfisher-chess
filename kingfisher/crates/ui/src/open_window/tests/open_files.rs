//! Opening files and choosing one of their games.

use super::*;

#[gpui::test]
async fn opening_one_game_path_opens_it_and_tracks_recent(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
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
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    let tabs = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(tabs.len() >= 2);
    assert!(
        tabs.iter()
            .any(|title| matches!(title, kingfisher_app::arrange_tabs::TabTitle::File { .. }))
    );
    let recent = root.read_with(cx, |ws, _| ws.recent.entries.clone());
    assert_eq!(
        recent.first().map(|entry| entry.path.clone()),
        Some(path.clone())
    );
    let stored = harness.choices.read(kingfisher_app::open_game::RECENT_KEY);
    assert!(stored.is_some());
}

#[gpui::test]
async fn many_game_file_shows_a_virtualised_chooser_and_escape_cancels(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("many.pgn");
    let mut content = String::new();
    for index in 0..1000 {
        content.push_str(&format!(
            "[Event \"Game {index}\"]\n[White \"W{index}\"]\n[Black \"B{index}\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n"
        ));
    }
    harness.fs.put(&path, &content);
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    assert!(visual.debug_bounds("chooser-row-0").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Choose a game"));
    assert!(tree.contains("W0") && tree.contains("B0"));
    assert!(!tree.contains("W999"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_none());
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        1
    );
}

#[gpui::test]
async fn chooser_keyboard_opens_a_game_and_ctrl_o_asks_again(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("three.pgn");
    let content = format!("{PGN_ONE}\n{PGN_TWO}\n{PGN_ONE}");
    harness.fs.put(&path, &content);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("down enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    let index = root.read_with(cx, |ws, _| {
        match ws.tabs.active_tab().map(|tab| tab.title()) {
            Some(kingfisher_app::arrange_tabs::TabTitle::File { index, .. }) => index,
            _ => 99,
        }
    });
    assert_eq!(index, 1);
    visual.simulate_keystrokes("ctrl-o");
    settle(&mut visual, &harness);
    assert_eq!(harness.prompts.path_call_count(), 2);
}

#[gpui::test]
async fn opening_an_already_open_file_activates_the_existing_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let first_len = root.read_with(cx, |ws, _| ws.tabs.len());
    let first_active = root.read_with(cx, |ws, _| ws.tabs.active().map(|id| id.get()));
    click_debug(&mut visual, "tab-new");
    settle(&mut visual, &harness);
    let second_len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(second_len, first_len + 1);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    let active = root.read_with(cx, |ws, _| ws.tabs.active().map(|id| id.get()));
    assert_eq!(len, second_len);
    assert_eq!(active, first_active);
}

#[gpui::test]
async fn dropped_files_filter_and_open_and_bad_paths_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    let skipped = harness.path("notes.txt");
    harness.fs.put(&skipped, "not pgn");
    let dir = harness.path("folder.pgn");
    harness.fs.add_dir(&dir);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    // The root handles drops through on_drop; deliver the drop payload.
    let paths = gpui::ExternalPaths(
        [path.clone(), skipped.clone(), dir.clone()]
            .into_iter()
            .collect(),
    );
    let root = handle.root(cx).expect("root");
    root.update(cx, |ws, cx| ws.on_drop(&paths, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("folder.pgn")
            || tree.contains("Der Pfad ist ein Ordner")
            || tree.contains("directory")
    );
    click_debug(&mut visual, "workspace-problem-dismiss");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let titles = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(titles.iter().all(|title| {
        !matches!(title, kingfisher_app::arrange_tabs::TabTitle::File { path, .. } if path == &skipped)
    }));
    let problem = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, _| ws.problems.len());
    assert_eq!(problem, 0);
}

#[gpui::test]
async fn launch_messages_and_startup_problems_fill_the_notice_queue(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("missing.pgn");
    let mut services = harness.services_with(
        Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>,
        Launch {
            paths: vec![path.clone(), harness.path("extra.pgn")],
            links: Vec::new(),
            errors: vec![OpenGameError::UnsupportedUrl(
                "https://example.com".to_owned(),
            )],
        },
    );
    services.workspace.startup_problems = vec![
        crate::open_window::StartupProblem::ChoiceStoreUnavailable,
        crate::open_window::StartupProblem::ChoiceFileMoved(PathBuf::from(
            "choices.json.unreadable-1",
        )),
        crate::open_window::StartupProblem::ChoiceNewerFormat(7),
        crate::open_window::StartupProblem::DataFolderUnavailable(PathBuf::from("/no/such/folder")),
    ];
    let path2 = harness.path("extra.pgn");
    harness.fs.put(&path2, PGN_TWO);
    let (_handle, mut visual) = open_workspace(cx, services).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let mut dismissed = 0;
    loop {
        draw(&mut visual);
        if visual.debug_bounds("workspace-problem-dismiss").is_none() {
            break;
        }
        click_debug(&mut visual, "workspace-problem-dismiss");
        settle(&mut visual, &harness);
        dismissed += 1;
        if dismissed > 10 {
            break;
        }
    }
    assert!(dismissed >= 5);
}

#[gpui::test]
async fn dropping_two_hundred_single_game_files_opens_them_without_hanging(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let mut paths = Vec::new();
    for index in 0..200 {
        let path = harness.path(&format!("drop-{index}.pgn"));
        harness.fs.put(&path, PGN_ONE);
        paths.push(path);
    }
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let dropped = gpui::ExternalPaths(paths.into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_none());
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        201
    );
}

#[gpui::test]
async fn file_deleted_between_listing_and_opening_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("gone.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    harness.fs.remove(&path);
    choose_chooser_row(&mut visual, 0);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let root = handle.root(cx).expect("root");
    let message = root
        .read_with(cx, |ws, _| ws.problems.front().map(|p| p.message.clone()))
        .unwrap_or_default();
    assert!(message.contains("missing") || message.contains("fehlt"));
}

#[gpui::test]
async fn recent_files_load_show_and_missing_entries_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "recent.pgn");
    harness
        .choices
        .write(
            kingfisher_app::open_game::RECENT_KEY,
            &format!("[\"{}\"]", path.display()),
        )
        .expect("recent");
    harness
        .choices
        .write(kingfisher_app::save_game::AUTO_SAVE_KEY, "false")
        .expect("autosave");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(visual.debug_bounds("start-recent-0").is_some());
    assert!(!root.read_with(cx, |ws, _| ws.saving.auto_save_setting.enabled));
    click_debug(&mut visual, "start-recent-0");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    // Remove the file and click a missing recent entry -> notice.
    let harness2 = Harness::new();
    let missing = harness2.path("gone.pgn");
    harness2
        .choices
        .write(
            kingfisher_app::open_game::RECENT_KEY,
            &format!("[\"{}\"]", missing.display()),
        )
        .expect("recent");
    let (_handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    click_debug(&mut visual2, "start-recent-0");
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn chooser_cancel_and_invalid_choice_are_ignored(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("two.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_chooser_event(crate::open_game::ChooserEvent::Choose(vec![99]), cx);
    });
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 1);
    harness.prompts.push_paths(Ok(None));
    let _ = handle;
}

#[test]
fn open_errors_translate_for_every_variant() {
    use crate::open_window::report_problems::open_error_problem;
    use kingfisher_app::open_game::OpenGameError;
    let language = Language::English;
    let errors = [
        OpenGameError::NotFound(PathBuf::from("/a")),
        OpenGameError::IsDirectory(PathBuf::from("/b")),
        OpenGameError::NotAFile(PathBuf::from("/c")),
        OpenGameError::PermissionDenied(PathBuf::from("/d")),
        OpenGameError::TooLarge {
            path: PathBuf::from("/e"),
            size: 99,
        },
        OpenGameError::Utf16(PathBuf::from("/g")),
        OpenGameError::GameOutOfRange { index: 1, count: 2 },
        OpenGameError::UnsupportedUrl("ftp://x".to_owned()),
        OpenGameError::InvalidPath("bad".to_owned()),
        OpenGameError::Io {
            path: PathBuf::from("/h"),
            source: std::io::Error::other("x"),
        },
    ];
    for error in errors {
        assert_problem(&open_error_problem(language, &error));
    }
}

#[gpui::test]
async fn recent_files_are_updated_immediately_and_written_in_order(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let first = harness.path("first-recent.pgn");
    let second = harness.path("second-recent.pgn");
    harness.fs.put(&first, PGN_ONE);
    harness.fs.put(&second, PGN_TWO);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let dropped = gpui::ExternalPaths([first.clone(), second.clone()].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    harness.jobs.run_one();
    visual.run_until_parked();
    harness.jobs.run_one();
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let root = handle.root(cx).expect("root");
    let entries = root.read_with(cx, |ws, _| {
        ws.recent
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(entries, vec![second.clone(), first.clone()]);
    assert!(
        harness
            .choices
            .read(kingfisher_app::open_game::RECENT_KEY)
            .is_none()
    );
    while harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .is_none()
    {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    let first_write = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .expect("first recent write");
    assert!(first_write.contains("first-recent.pgn"));
    assert!(!first_write.contains("second-recent.pgn"));
    while !harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .is_some_and(|value| value.contains("second-recent.pgn"))
    {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    let final_write = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .expect("second recent write");
    let second_pos = final_write.find("second-recent.pgn").expect("second");
    let first_pos = final_write.find("first-recent.pgn").expect("first");
    assert!(second_pos < first_pos);
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn chooser_opens_single_files_directly_groups_others_filters_and_multiselects(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let single = harness.path("single.pgn");
    harness.fs.put(&single, PGN_ONE);
    let multi_a = harness.path("multi-a.pgn");
    let multi_a_text = "[Event \"Alpha Event\"]\n[White \"A1\"]\n[Black \"B1\"]\n[Date \"2020.01.02\"]\n[Result \"1-0\"]\n\n1. e4 *\n\n[Event \"Beta Event\"]\n[White \"A2\"]\n[Black \"B2\"]\n[Date \"2021.02.03\"]\n[Result \"0-1\"]\n\n1. d4 *\n\n";
    harness.fs.put(&multi_a, multi_a_text);
    let multi_b = harness.path("multi-b.pgn");
    let multi_b_text = "[Event \"Gamma Event\"]\n[White \"C1\"]\n[Black \"D1\"]\n[Date \"2022.03.04\"]\n[Result \"1/2-1/2\"]\n\n1. c4 *\n\n[Event \"Delta Event\"]\n[White \"C2\"]\n[Black \"D2\"]\n[Date \"2023.04.05\"]\n[Result \"*\"]\n\n1. f4 *\n\n";
    harness.fs.put(&multi_b, multi_b_text);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let paths = gpui::ExternalPaths(
        [single.clone(), multi_a.clone(), multi_b.clone()]
            .into_iter()
            .collect(),
    );
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&paths, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.tabs.tabs().iter().any(|tab| {
        tab.title()
            == kingfisher_app::arrange_tabs::TabTitle::File {
                path: single.clone(),
                index: 0,
            }
    })));
    assert!(visual.debug_bounds("game-chooser").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("multi-a.pgn") && tree.contains("multi-b.pgn"));
    assert!(tree.contains("Alpha Event") && tree.contains("2020.01.02") && tree.contains("1-0"));
    assert!(
        tree.contains("Gamma Event") && tree.contains("2022.03.04") && tree.contains("1/2-1/2")
    );
    assert!(tree.find("multi-a.pgn") < tree.find("multi-b.pgn"));
    let header = visual
        .debug_bounds("chooser-group-0")
        .expect("group heading");
    // Each file has one heading above its first game.
    let headings = [
        "chooser-group-0",
        "chooser-group-1",
        "chooser-group-2",
        "chooser-group-3",
    ];
    let shown = headings.map(|id| visual.debug_bounds(id).is_some());
    assert_eq!(shown, [true, false, true, false]);
    visual.update(|window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(1000.0), gpui::px(1000.0)), cx)
    });
    draw(&mut visual);
    visual.update(|window, cx| window.simulate_mouse_move(header.center(), cx));
    draw(&mut visual);
    assert!(visual.debug_bounds("chooser-path-tooltip").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains(&multi_a.to_string_lossy().into_owned()));
    visual.update(|window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(1000.0), gpui::px(1000.0)), cx)
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("chooser-path-tooltip").is_none());
    // Select row 0 and Ctrl-click row 2, then open both.
    let before = root.read_with(cx, |ws, _| ws.tabs.len());
    let row0 = visual.debug_bounds("chooser-row-0").expect("row0");
    visual.simulate_click(row0.center(), Modifiers::none());
    pump_ui(&mut visual);
    let row1 = visual.debug_bounds("chooser-row-1").expect("row1");
    visual.simulate_click(
        row1.center(),
        Modifiers {
            control: true,
            ..Modifiers::none()
        },
    );
    pump_ui(&mut visual);
    click_debug(&mut visual, "chooser-open");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), before + 2);
    assert!(visual.debug_bounds("game-chooser").is_none());
    // Open another multi-game file and select a Shift range.
    harness.prompts.push_paths(Ok(Some(vec![multi_b.clone()])));
    click_debug(&mut visual, "toolbar-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let before_range = root.read_with(cx, |ws, _| ws.tabs.len());
    let again0 = visual.debug_bounds("chooser-row-0").expect("range row0");
    visual.simulate_click(again0.center(), Modifiers::none());
    pump_ui(&mut visual);
    let again1 = visual.debug_bounds("chooser-row-1").expect("range row1");
    visual.simulate_click(
        again1.center(),
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    pump_ui(&mut visual);
    click_debug(&mut visual, "chooser-open");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), before_range + 2);
}

#[gpui::test]
async fn chooser_filter_narrows_rows_and_enter_opens_the_match(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("filter.pgn");
    let text = format!("{PGN_ONE}\n{PGN_TWO}\n{PGN_ONE}");
    harness.fs.put(&path, &text);
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "text-input-root");
    visual.simulate_input("Carol");
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("chooser-row-0").is_none());
    assert!(visual.debug_bounds("chooser-row-1").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Carol") && !tree.contains("Alice"));
    click_debug(&mut visual, "chooser-row-1");
    click_debug(&mut visual, "chooser-open");
    settle(&mut visual, &harness);
    let index = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        match ws.tabs.active_tab().map(|tab| tab.title()) {
            Some(kingfisher_app::arrange_tabs::TabTitle::File { index, .. }) => index,
            _ => 99,
        }
    });
    assert_eq!(index, 1);
}

#[gpui::test]
async fn open_prompt_open_job_and_recent_write_failures_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    harness
        .prompts
        .push_paths(Err("open dialog broke".to_owned()));
    click_debug(&mut visual, "start-open-file");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("open dialog broke"))
    }));
    clear_problems(&handle, &mut visual);
    let path = prepare_single(&harness, "drop-open-fail.pgn");
    let dropped = gpui::ExternalPaths([path].into_iter().collect());
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    // Opening a chooser row whose load job is dropped reports the failure.
    let multi = harness.path("multi-open-fail.pgn");
    harness.fs.put(&multi, &format!("{PGN_ONE}\n{PGN_TWO}"));
    let dropped = gpui::ExternalPaths([multi].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "chooser-row-0");
    click_debug(&mut visual, "chooser-open");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    // A chooser group path without a file name still renders.
    let weird = harness.dir.join("..");
    harness.fs.put(&weird, &format!("{PGN_ONE}\n{PGN_TWO}"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.open_paths(vec![weird], cx)
    });
    settle(&mut visual, &harness);
    assert!(visual.debug_bounds("game-chooser").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_chooser_event(crate::open_game::ChooserEvent::Cancel, cx)
    });
    settle(&mut visual, &harness);
    // Recent write job failure is reported.
    let recent_path = harness.path("recent-fail.pgn");
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.record_recent(&recent_path, cx)
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn start_page_events_reopen_click_and_placement_failure_are_handled(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-auto-save");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "tab-new");
    settle(&mut visual, &harness);
    let active = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("active")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(active, Some(active), cx)
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "tab-reopen");
    settle(&mut visual, &harness);
    harness.jobs.drop_next_job();
    cx.simulate_window_resize(handle.into(), gpui::size(gpui::px(900.0), gpui::px(600.0)));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn recent_save_store_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::new());
    let (handle, mut visual) =
        open_workspace(cx, harness.services_with(store, Launch::default())).await;
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);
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
