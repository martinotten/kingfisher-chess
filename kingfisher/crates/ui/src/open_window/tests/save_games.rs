//! Saving games into their files, and what stands in the way.

use super::*;

async fn open_two_games_of_same_file(
    cx: &mut TestAppContext,
    harness: &Harness,
    path: &Path,
) -> (
    WindowHandle<Workspace>,
    VisualTestContext,
    kingfisher_app::arrange_tabs::TabId,
    kingfisher_app::arrange_tabs::TabId,
) {
    harness
        .prompts
        .push_paths(Ok(Some(vec![path.to_path_buf()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, harness);
    choose_chooser_row(&mut visual, 0);
    settle(&mut visual, harness);
    let first = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("first")
    });
    harness
        .prompts
        .push_paths(Ok(Some(vec![path.to_path_buf()])));
    click_debug(&mut visual, "toolbar-open");
    settle(&mut visual, harness);
    draw(&mut visual);
    choose_chooser_row(&mut visual, 1);
    settle(&mut visual, harness);
    let second = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("second")
    });
    draw(&mut visual);
    (handle, visual, first, second)
}

fn edit_active_comment(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    text: &str,
) {
    let text = text.to_owned();
    workspace_click(handle, visual, move |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_game_update(
            id,
            &mut |game| {
                let node = game.tree().root();
                let child = game
                    .tree()
                    .children(node)
                    .and_then(|c| c.first().copied())
                    .unwrap_or(node);
                drop(game.apply(kingfisher_domain::edit_tree::Edit::SetComment {
                    node: child,
                    text: text.clone(),
                }));
            },
            cx,
        );
    });
}

#[gpui::test]
async fn save_writes_changed_game_back_to_its_file_and_clears_mark(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "save.pgn");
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
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(tree.contains("Unsaved changes"));
    assert!(tree.contains("Moves"));
    assert!(!tree.contains("Moves · unsaved"));
    assert!(harness.fs.text(&path).unwrap().contains("e4"));
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    let written = harness.fs.text(&path).unwrap();
    assert!(written.contains("{") || written.contains("$3") || written.contains("!!"));
    let root = handle.root(cx).expect("root");
    let unsaved = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().map(|tab| tab.content().is_unsaved())
    });
    assert_eq!(unsaved, Some(false));
    let clean_tree = a11y(&mut visual);
    assert!(!clean_tree.contains("•"), "{clean_tree}");
    assert!(!clean_tree.contains("Unsaved changes"), "{clean_tree}");
    assert!(!clean_tree.contains("unsaved"), "{clean_tree}");
    // Ctrl+S with nothing changed still runs a clean save.
    visual.simulate_keystrokes("ctrl-s");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn unsaved_and_file_issue_marks_stay_visible_with_accessibility_and_tooltip(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(
        &harness,
        "a-very-long-file-name-that-truncates-in-the-tab-bar.pgn",
    );
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tab = visual
        .debug_bounds(leak_tab_id(&format!("tab-{file_id}")))
        .expect("tab");
    let close = visual
        .debug_bounds(leak_tab_id(&format!("tab-close-{file_id}")))
        .expect("close");
    let mark = visual
        .debug_bounds(leak_tab_id(&format!("tab-mark-{file_id}")))
        .expect("unsaved mark");
    assert!(mark.origin.x >= tab.origin.x);
    assert!(mark.origin.x + mark.size.width <= close.origin.x);
    assert!(f32::from(mark.size.width) > 0.0);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("a-very-long-file-name-that-truncates-in-the-tab-bar.pgn · game 1"),
        "{tree}"
    );
    assert!(tree.contains("Unsaved changes"), "{tree}");
    assert!(tree.contains("This tab has unsaved changes."), "{tree}");
    visual.simulate_mouse_move(mark.center(), None, Modifiers::none());
    draw(&mut visual);
    let hovered = a11y(&mut visual);
    assert!(
        hovered.contains("This tab has unsaved changes."),
        "{hovered}"
    );

    let issue_path = path.clone();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let tab = ws.tabs.tab_mut(file_id).expect("tab");
        let game = tab.content_mut().as_game_mut().expect("game");
        game.set_file_issue(Some(kingfisher_app::locate_game::TabIssue::FileChanged {
            path: issue_path,
        }));
        ws.sync_tabs(cx);
    });
    draw(&mut visual);
    assert!(
        visual
            .debug_bounds(leak_tab_id(&format!("tab-mark-{file_id}")))
            .is_some()
    );
    let issue_tree = a11y(&mut visual);
    assert!(issue_tree.contains("File issue"), "{issue_tree}");
    assert!(
        issue_tree.contains("This tab's file is missing, changed or unreadable."),
        "{issue_tree}"
    );
}

fn leak_tab_id(id: &str) -> &'static str {
    Box::leak(id.to_owned().into_boxed_str())
}

#[gpui::test]
async fn save_as_cancels_and_reports_prompt_errors(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Ok(None));
    click_debug(&mut visual, "toolbar-save-as");
    settle(&mut visual, &harness);
    assert_eq!(harness.prompts.new_path_calls().len(), 1);
    assert_eq!(
        harness.prompts.new_path_calls()[0].1.as_deref(),
        Some("game.pgn")
    );
    harness
        .prompts
        .push_new_path(Err("dialog broke".to_owned()));
    click_debug(&mut visual, "toolbar-save-as");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn save_as_writes_a_new_file_and_asks_to_replace_on_existing_target(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    let destination = harness.path("new.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    click_debug(&mut visual, "toolbar-save-as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&destination));
    let root = handle.root(cx).expect("root");
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::File { path, .. }) if path == destination
    ));
    harness.prompts.push_new_path(Ok(Some(destination)));
    visual.simulate_keystrokes("ctrl-shift-s");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-replace");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let unsaved = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().map(|tab| tab.content().is_unsaved())
    });
    assert_eq!(unsaved, Some(false));
}

#[gpui::test]
async fn changed_elsewhere_can_cancel_or_reload_from_disk(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "changed.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, PGN_TWO);
    click_run(&mut visual, &harness, "toolbar-save");
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Overwrite") || tree.contains("changed"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_none());
    click_run(&mut visual, &harness, "toolbar-save");
    click_run(&mut visual, &harness, "dialog-choice-reload");
    let pgn = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.pgn())
    });
    assert!(pgn.unwrap_or_default().contains("Carol"));
}

#[gpui::test]
async fn changed_elsewhere_overwrite_preserves_other_games(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "overwrite.pgn");
    let (_handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, &format!("{PGN_TWO}\n{PGN_ONE}"));
    click_run(&mut visual, &harness, "toolbar-save");
    click_run(&mut visual, &harness, "dialog-choice-overwrite");
    let final_text = harness.fs.text(&path).unwrap();
    assert!(final_text.contains("Carol"));
    assert!(final_text.contains("Alice"));
}

#[gpui::test]
async fn read_only_file_offers_save_as_and_encoding_errors_offer_choices(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "readonly.pgn");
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
    harness.fs.set_read_only(&path);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("saved-elsewhere.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
    let root = handle.root(cx).expect("root");
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::File { path, .. }) if path == new_path
    ));
}

#[gpui::test]
async fn unrepresentable_character_can_convert_the_file_to_utf8(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("latin1.pgn");
    let latin1 = b"[Event \"Old\"]\n[White \"Ren\xe9\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n";
    harness.fs.put_bytes(&path, latin1);
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_active_comment(&handle, &mut visual, "smile \u{1f600}");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_run(&mut visual, &harness, "toolbar-save");
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_run(&mut visual, &harness, "dialog-choice-convert_utf8");
    let written = harness.fs.bytes(&path).expect("file rewritten");
    assert!(
        String::from_utf8(written)
            .unwrap_or_default()
            .contains("\u{1f600}")
    );
}

#[gpui::test]
async fn utf16_file_changes_offer_save_as(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "utf16.pgn");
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
    let utf16: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain(PGN_GAME.encode_utf16().flat_map(|unit| unit.to_le_bytes()))
        .collect();
    harness.fs.put_bytes(&path, &utf16);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("utf8.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.dialogs.dialog.is_none()));
}

#[gpui::test]
async fn two_tabs_of_one_file_save_back_to_back_without_losing_either(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("both.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    let (handle, mut visual, first_tab, second_tab) =
        open_two_games_of_same_file(cx, &harness, &path).await;
    let root = handle.root(cx).expect("root");
    assert_ne!(first_tab, second_tab);
    edit_active_comment(&handle, &mut visual, "second edit");
    advance_ui(&mut visual);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(first_tab, cx)
    });
    pump_ui(&mut visual);
    edit_active_comment(&handle, &mut visual, "first edit");
    advance_ui(&mut visual);
    queue_in_place_save(&handle, &mut visual, first_tab);
    queue_in_place_save(&handle, &mut visual, second_tab);
    pump_ui(&mut visual);
    assert_eq!(harness.jobs.pending(), 2);
    harness.jobs.run_next();
    harness.jobs.run_next();
    settle(&mut visual, &harness);
    let text = harness.fs.text(&path).unwrap();
    assert!(text.contains("first edit"));
    assert!(text.contains("second edit"));
    let unsaved: Vec<bool> = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.content().is_unsaved())
            .collect()
    });
    assert!(unsaved.iter().all(|value| !value));
}

#[gpui::test]
async fn missing_game_during_save_offers_save_as(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "lost.pgn");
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
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-overwrite");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("recovered.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
}

#[gpui::test]
async fn manual_save_io_failure_is_reported_and_tab_stays_unsaved(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "iofail.pgn");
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
    harness.fs.fail_save_write(true);
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("Could not write"))
    }));
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .is_some_and(|tab| tab.content().is_unsaved())
    }));
}

#[gpui::test]
async fn open_comments_are_finished_before_save_as_switch_close_reopen_quit_and_drop(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "comments.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });

    // Save
    open_comment_and_type(&mut visual, "offen");
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.text(&path).unwrap().contains("offen"));
    assert!(visual.debug_bounds("edit-comment-editor").is_none());

    // Save as
    visual.simulate_keystrokes("right d");
    visual.simulate_input("gesichert");
    visual.run_until_parked();
    let destination = harness.path("comment-copy.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save-as");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.text(&destination).unwrap().contains("gesichert"));
    draw(&mut visual);
    pump_ui(&mut visual);

    // Switch tabs
    visual.simulate_keystrokes("right d");
    visual.simulate_input("wechsel");
    visual.run_until_parked();
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, file_id).contains("wechsel"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(file_id, cx)
    });
    pump_ui(&mut visual);
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("tabwechsel");
    visual.run_until_parked();
    visual.simulate_keystrokes("ctrl-tab");
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, file_id).contains("tabwechsel"));

    // Close and reopen
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(file_id, cx)
    });
    pump_ui(&mut visual);
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("wieder");
    visual.run_until_parked();
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    assert!(game_pgn(&handle, cx, file_id).contains("wieder"));
    click_debug(&mut visual, "dialog-choice-discard");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().any(|tab| {
            tab.content()
                .as_game()
                .is_some_and(|game| game.pgn().contains("wieder"))
        })
    }));

    // Quit
    let active = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("active")
    });
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("beenden");
    visual.run_until_parked();
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    assert!(game_pgn(&handle, cx, active).contains("beenden"));
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);

    // Drop another file while a comment is open
    let dropped = harness.path("dropped.pgn");
    harness.fs.put(&dropped, PGN_ONE);
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("fallen");
    visual.run_until_parked();
    let paths = gpui::ExternalPaths([dropped].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&paths, cx));
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, active).contains("fallen"));
}

#[gpui::test]
async fn conflict_dialog_describes_choices_focuses_save_as_and_uses_real_plurals(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "conflict.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, PGN_TWO);
    click_run(&mut visual, &harness, "toolbar-save");
    let tree = a11y(&mut visual);
    assert!(tree.contains("Save as…"));
    assert!(tree.contains("Overwrites the file") || tree.contains("Überschreibt"));
    assert!(tree.contains("Discards your changes") || tree.contains("Verwirft"));
    assert!(tree.contains("Saves your game") || tree.contains("Speichert"));
    let focused = handle.update(&mut visual, |ws, window, cx| {
        let dialog = ws.decision_dialog.read(cx);
        dialog.focus_handle(cx).is_focused(window)
    });
    assert!(focused.expect("window"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("1 tab has") || tree.contains("1 Tab hat"),
        "singular quit message missing: {tree}"
    );
    assert!(!tree.contains("1 tab(s)") && !tree.contains("1 Tab(s)"));
    let _ = handle;
}

#[test]
fn save_errors_have_understandable_dialog_choices() {
    use kingfisher_app::save_game::SaveGameError;
    let language = Language::English;
    let errors = [
        SaveGameError::ChangedElsewhere(PathBuf::from("/a")),
        SaveGameError::ReadOnly(PathBuf::from("/b")),
        SaveGameError::AlreadyExists(PathBuf::from("/c")),
        SaveGameError::EncodingUnsupported(PathBuf::from("/d")),
        SaveGameError::UnrepresentableCharacter {
            path: PathBuf::from("/e"),
            character: 'x',
        },
        SaveGameError::AmbiguousGame {
            path: PathBuf::from("/f"),
            index: 0,
        },
        SaveGameError::GameMissing {
            path: PathBuf::from("/g"),
            index: 0,
        },
        SaveGameError::Io {
            path: PathBuf::from("/h"),
            source: std::io::Error::other("x"),
        },
    ];
    for error in errors {
        let spec = crate::save_game::save_error_spec(language, &error);
        assert!(!spec.title.is_empty() && !spec.message.is_empty());
        assert!(spec.choices.iter().any(|choice| choice.id == "cancel"));
    }
    let quit = crate::save_game::quit_spec(language, 2, true);
    assert!(quit.choices.iter().any(|choice| choice.id == "save_all"));
    let quit_clean = crate::save_game::quit_spec(language, 1, false);
    assert!(
        quit_clean
            .choices
            .iter()
            .any(|choice| choice.id == "discard_all")
    );
    assert_eq!(quit_clean.message, "1 tab has unsaved changes.");
    let quit_two = crate::save_game::quit_spec(language, 2, false);
    assert_eq!(quit_two.message, "2 tabs have unsaved changes.");
    let quit_issue_one = crate::save_game::quit_spec(language, 1, true);
    assert_eq!(
        quit_issue_one.message,
        "1 tab has unsaved changes or file problems."
    );
    let german = crate::save_game::quit_spec(Language::German, 1, false);
    assert_eq!(german.message, "1 Tab hat ungespeicherte Änderungen.");
    let german_two = crate::save_game::quit_spec(Language::German, 2, false);
    assert_eq!(
        german_two.message,
        "2 Tabs haben ungespeicherte Änderungen."
    );
    let changed = crate::save_game::save_error_spec(
        language,
        &SaveGameError::ChangedElsewhere(PathBuf::from("/a")),
    );
    assert_eq!(changed.preferred, Some("save_as"));
    assert!(changed.choices.iter().any(|choice| choice.id == "save_as"));
    assert!(
        changed
            .choices
            .iter()
            .all(|choice| !choice.description.is_empty())
    );
}
