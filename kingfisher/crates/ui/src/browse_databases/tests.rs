#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "each test drives several real key and mouse interactions in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    Entity, ExternalPaths, FileDropEvent, Focusable, InputEvent, KeyDownEvent, Keystroke,
    Modifiers, TestAppContext, VisualTestContext,
};
use kingfisher_app::browse_databases::{
    DatabaseCreateForm, DatabaseCreated, DatabaseDamage, DatabaseDamageKind, DatabaseEntry,
    DatabaseExportProgress, DatabaseExportRequest, DatabaseExportSummary, DatabaseImportPhase,
    DatabaseImportProgress, DatabaseImportRequest, DatabaseImportSummary, ManageDatabasesError,
    ManageDatabasesState,
};

use super::{ManageDatabasesAccess, ManageDatabasesEvent, ManageDatabasesView};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

struct Fixture {
    view: Entity<ManageDatabasesView>,
    state: Rc<RefCell<ManageDatabasesState>>,
    events: Rc<RefCell<Vec<ManageDatabasesEvent>>>,
}

fn entry(name: &str, title: &str, games: u64) -> DatabaseEntry {
    DatabaseEntry {
        path: PathBuf::from(format!("/tmp/db/{name}.duckdb")),
        title: title.into(),
        description: "Test".into(),
        bytes: 2 * 1024 * 1024,
        games,
        players: 42,
        first_year: Some(2023),
        last_year: Some(2024),
    }
}

fn ready_state() -> ManageDatabasesState {
    let mut state = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
    let generation = state.begin_list();
    assert!(state.finish_list(
        generation,
        Ok(vec![entry("a", "Alpha", 10), entry("b", "Beta", 20),])
    ));
    state
}

fn open(
    cx: &mut TestAppContext,
    initial: ManageDatabasesState,
) -> (Fixture, &mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let state = Rc::new(RefCell::new(initial));
    let reader = Rc::clone(&state);
    let access = ManageDatabasesAccess::new(move |_| Some(reader.borrow().clone()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = ManageDatabasesView::new(access, cx);
        let sink = Rc::clone(&sink);
        view.set_event_handler(move |event, _| sink.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    (
        Fixture {
            view,
            state,
            events,
        },
        visual,
    )
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

fn refresh(fixture: &Fixture, visual: &mut VisualTestContext) {
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    draw(visual);
}

#[gpui::test]
async fn list_keys_and_mouse_select_open_and_start_operations(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let row = visual.debug_bounds("manage-row-1").expect("second row");
    visual.simulate_click(row.center(), Modifiers::none());
    assert!(
        fixture
            .events
            .borrow()
            .contains(&ManageDatabasesEvent::Select(PathBuf::from(
                "/tmp/db/b.duckdb"
            )))
    );
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.focus_list(window, cx));
    });
    visual.simulate_keystrokes("home end enter");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::OpenDatabase(PathBuf::from(
            "/tmp/db/b.duckdb"
        )))
    );

    fixture
        .state
        .borrow_mut()
        .select(std::path::Path::new("/tmp/db/a.duckdb"));
    refresh(&fixture, visual);
    let open = visual.debug_bounds("manage-open").expect("open button");
    visual.simulate_click(open.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::OpenDatabase(PathBuf::from(
            "/tmp/db/a.duckdb"
        )))
    );
    let import = visual.debug_bounds("manage-import").expect("import button");
    visual.simulate_click(import.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::Import(PathBuf::from(
            "/tmp/db/a.duckdb"
        )))
    );
    let export = visual.debug_bounds("manage-export").expect("export button");
    visual.simulate_click(export.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::Export(PathBuf::from(
            "/tmp/db/a.duckdb"
        )))
    );

    let rename = visual.debug_bounds("manage-rename").expect("rename button");
    visual.simulate_click(rename.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::AskRename(PathBuf::from(
            "/tmp/db/a.duckdb"
        )))
    );
    let remove_button = visual.debug_bounds("manage-remove").expect("remove button");
    visual.simulate_click(remove_button.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::AskRemove(PathBuf::from(
            "/tmp/db/a.duckdb"
        )))
    );
    let refresh_button = visual
        .debug_bounds("manage-refresh")
        .expect("refresh button");
    visual.simulate_click(refresh_button.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::Refresh)
    );
    let events = fixture.events.borrow().len();
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| {
            view.state.as_mut().expect("state").clear_selection();
            view.emit(ManageDatabasesEvent::Refresh, cx);
        });
    });
    for id in [
        "manage-open",
        "manage-import",
        "manage-export",
        "manage-rename",
        "manage-remove",
    ] {
        let button = visual.debug_bounds(id).expect("toolbar button");
        visual.simulate_click(button.center(), Modifiers::none());
    }
    assert_eq!(fixture.events.borrow().len(), events + 1);
}

#[gpui::test]
async fn remove_question_and_rename_form_require_confirmation(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    fixture
        .state
        .borrow_mut()
        .select(std::path::Path::new("/tmp/db/a.duckdb"));
    refresh(&fixture, visual);
    let remove = visual.debug_bounds("manage-remove").expect("remove button");
    visual.simulate_click(remove.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::AskRemove(PathBuf::from(
            "/tmp/db/a.duckdb"
        )))
    );
    assert!(
        fixture
            .state
            .borrow_mut()
            .ask_remove(std::path::Path::new("/tmp/db/a.duckdb"))
    );
    refresh(&fixture, visual);
    let confirm = visual
        .debug_bounds("manage-remove-confirm")
        .expect("confirm remove");
    visual.simulate_click(confirm.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::ConfirmRemove)
    );

    assert!(
        fixture
            .state
            .borrow_mut()
            .ask_rename(std::path::Path::new("/tmp/db/a.duckdb"))
    );
    refresh(&fixture, visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.rename_input.update(cx, |input, cx| {
                input.focus(window, cx);
            });
        });
    });
    visual.simulate_keystrokes("x");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::RenameEdited("a.duckdbx".into()))
    );
    fixture
        .state
        .borrow_mut()
        .edit_rename("renamed.duckdb".into());
    refresh(&fixture, visual);
    let save = visual
        .debug_bounds("manage-rename-save")
        .expect("rename save");
    visual.simulate_click(save.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::ConfirmRename)
    );
    let cancel = visual
        .debug_bounds("manage-rename-cancel")
        .expect("rename cancel");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRename)
    );
}

#[gpui::test]
async fn create_form_typing_and_import_progress_and_summary_render(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.create_title.update(cx, |input, cx| {
                input.focus(window, cx);
            });
        });
    });
    visual.simulate_input("My games");
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::EditCreate(DatabaseCreateForm { title, .. })) if title == "My games"
    ));
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.create_path.update(cx, |input, cx| {
                input.focus(window, cx);
            });
        });
    });
    visual.simulate_input("/tmp/new.duckdb");
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::EditCreate(DatabaseCreateForm { target, .. })) if target.ends_with("new.duckdb")
    ));
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.create_description.update(cx, |input, cx| {
                input.focus(window, cx);
            });
        });
    });
    visual.simulate_input("Description");
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::EditCreate(DatabaseCreateForm { description, .. })) if description == "Description"
    ));
    let create = visual
        .debug_bounds("manage-create-submit")
        .expect("create button");
    visual.simulate_click(create.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::Create)
    );
    let (create_generation, _) = fixture.state.borrow_mut().create_mut().begin();
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-create-progress").is_some());
    let cancel_create = visual
        .debug_bounds("manage-cancel-create")
        .expect("cancel create");
    visual.simulate_click(cancel_create.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRunning)
    );
    assert!(fixture.state.borrow_mut().create_mut().finish(
        create_generation,
        Ok(DatabaseCreated {
            path: PathBuf::from("/tmp/db/new.duckdb"),
            title: "New".into(),
            description: String::new(),
        })
    ));
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-create-result").is_some());

    let request = DatabaseImportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        sources: vec![PathBuf::from("/tmp/a.pgn")],
    };
    let (generation, _) = fixture.state.borrow_mut().import_mut().begin(request);
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-import-progress").is_some());
    let progress = DatabaseImportProgress {
        bytes_read: 100,
        games: 10,
        damaged_games: 1,
        phase: DatabaseImportPhase::Sorting,
    };
    assert!(
        fixture
            .state
            .borrow_mut()
            .import_mut()
            .apply_progress(generation, progress)
    );
    refresh(&fixture, visual);
    let cancel = visual
        .debug_bounds("manage-cancel-import")
        .expect("cancel import");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRunning)
    );
    for (game, kind) in [
        DatabaseDamageKind::InvalidFen,
        DatabaseDamageKind::UnsupportedVariant,
        DatabaseDamageKind::IllegalMove,
        DatabaseDamageKind::UnterminatedComment,
        DatabaseDamageKind::TooLarge,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(fixture.state.borrow_mut().import_mut().apply_damage(
            generation,
            DatabaseDamage {
                source: PathBuf::from("/tmp/a.pgn"),
                game: game as u64 + 1,
                byte_offset: 10,
                kind,
            }
        ));
    }
    assert!(fixture.state.borrow_mut().import_mut().finish(
        generation,
        Ok(DatabaseImportSummary {
            bytes_read: 100,
            games: 10,
            skipped_games: 1,
            damaged_games: 5,
        })
    ));
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-import-summary").is_some());
}

#[gpui::test]
async fn export_progress_done_and_errors_offer_actions(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let request = DatabaseExportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        target: PathBuf::from("/tmp/games.pgn"),
    };
    let (generation, _) = fixture.state.borrow_mut().export_mut().begin(request);
    assert!(fixture.state.borrow_mut().export_mut().apply_progress(
        generation,
        DatabaseExportProgress {
            games: 4,
            bytes: 4096,
        }
    ));
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-export-progress").is_some());
    let cancel = visual
        .debug_bounds("manage-cancel-export")
        .expect("cancel export");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRunning)
    );
    assert!(fixture.state.borrow_mut().export_mut().finish(
        generation,
        Ok(DatabaseExportSummary {
            games: 4,
            bytes: 4096,
        })
    ));
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-export-done").is_some());

    fixture
        .state
        .borrow_mut()
        .finish_operation(Err(ManageDatabasesError::File("disk full".into())));
    refresh(&fixture, visual);
    let dismiss = visual
        .debug_bounds("manage-error-dismiss")
        .expect("dismiss error");
    visual.simulate_click(dismiss.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::DismissError)
    );
}

#[gpui::test]
async fn empty_list_remove_cancel_and_entry_variants_render(cx: &mut TestAppContext) {
    let mut state = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
    let generation = state.begin_list();
    assert!(state.finish_list(generation, Ok(vec![])));
    let (fixture, visual) = open(cx, state);
    assert!(visual.debug_bounds("manage-empty").is_some());

    let mut listed = ready_state();
    listed.select(std::path::Path::new("/tmp/db/a.duckdb"));
    assert!(listed.ask_remove(std::path::Path::new("/tmp/db/a.duckdb")));
    *fixture.state.borrow_mut() = listed;
    refresh(&fixture, visual);
    let cancel = visual
        .debug_bounds("manage-remove-cancel")
        .expect("cancel remove");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRemove)
    );

    let mut varied = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
    let generation = varied.begin_list();
    let mut same_year = entry("same", "", 1);
    same_year.first_year = Some(2024);
    same_year.last_year = Some(2024);
    let mut first_only = entry("first", "First", 2);
    first_only.first_year = Some(2023);
    first_only.last_year = None;
    let mut no_dates = entry("none", "None", 3);
    no_dates.first_year = None;
    no_dates.last_year = None;
    no_dates.bytes = 512;
    assert!(varied.finish_list(generation, Ok(vec![same_year, first_only, no_dates])));
    *fixture.state.borrow_mut() = varied;
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-row-2").is_some());
}

#[gpui::test]
async fn dropped_pgn_files_emit_import_event(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    assert!(visual.debug_bounds("manage-drop-hint").is_some());
    let mut paths = ExternalPaths(Default::default());
    paths.0.push(PathBuf::from("/tmp/dropped.pgn"));
    let page = visual
        .debug_bounds("manage-databases-view")
        .expect("page bounds");
    let position = page.center();
    visual.update(|window, cx| {
        window.dispatch_event(
            FileDropEvent::Entered {
                position,
                paths: paths.clone(),
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(FileDropEvent::Submit { position }.to_platform_input(), cx);
    });
    visual.run_until_parked();
    assert!(
        fixture
            .events
            .borrow()
            .contains(&ManageDatabasesEvent::DropImport(vec![PathBuf::from(
                "/tmp/dropped.pgn"
            )]))
    );
}

fn key_event(key: &str) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers::none(),
            key: key.to_owned(),
            key_char: None,
        },
        is_held: false,
        prefer_character_input: false,
    }
}

fn press_database_key(fixture: &Fixture, visual: &mut VisualTestContext, key: &str) {
    let event = key_event(key);
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.on_game_key(&event, window, cx));
    });
}

#[gpui::test]
async fn databases_keys_stale_entries_double_click_and_missing_state(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    for key in ["down", "up", "home", "end", "other", "enter"] {
        press_database_key(&fixture, visual, key);
    }
    assert!(
        fixture
            .events
            .borrow()
            .iter()
            .any(|event| matches!(event, ManageDatabasesEvent::OpenDatabase(_)))
    );

    fixture
        .state
        .borrow_mut()
        .select(std::path::Path::new("/tmp/db/a.duckdb"));
    refresh(&fixture, visual);
    visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, _| view.selected_index = Some(99));
    });
    press_database_key(&fixture, visual, "enter");
    press_database_key(&fixture, visual, "other");
    visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, _| view.selected_index = None);
    });
    press_database_key(&fixture, visual, "down");
    fixture.state.borrow_mut().mark_stale();
    refresh(&fixture, visual);
    let row = visual.debug_bounds("manage-row-0").expect("row");
    visual.update(|window, cx| {
        window.dispatch_event(
            gpui::MouseDownEvent {
                position: row.center(),
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: 2,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            gpui::MouseUpEvent {
                position: row.center(),
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: 2,
            }
            .to_platform_input(),
            cx,
        );
    });
    visual.run_until_parked();
    assert!(fixture.events.borrow().iter().any(|event| matches!(
        event,
        ManageDatabasesEvent::OpenDatabase(path) if path.ends_with("b.duckdb") || path.ends_with("a.duckdb")
    )));

    let mut empty = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
    let generation = empty.begin_list();
    assert!(empty.finish_list(generation, Ok(vec![])));
    let (empty_fixture, visual) = open(cx, empty);
    press_database_key(&empty_fixture, visual, "down");
    press_database_key(&empty_fixture, visual, "enter");

    let (view, visual) = cx.add_window_view(|_, cx| {
        ManageDatabasesView::new(ManageDatabasesAccess::new(|_| None), cx)
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.refresh(cx);
            assert!(view.state().is_none());
            view.focus_list(window, cx);
            let _ = view.focus_handle(cx);
            let event = key_event("down");
            view.on_game_key(&event, window, cx);
        });
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
}

#[gpui::test]
async fn databases_import_elapsed_and_formatting_helpers_cover_branches(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let request = DatabaseImportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        sources: Vec::new(),
    };
    let (generation, _) = fixture.state.borrow_mut().import_mut().begin(request);
    refresh(&fixture, visual);
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, _| {
            view.import_started = None;
        });
    });
    draw(visual);
    assert!(visual.debug_bounds("manage-import-progress").is_some());
    fixture.state.borrow_mut().import_mut().apply_progress(
        generation,
        DatabaseImportProgress {
            bytes_read: 100,
            games: 10,
            damaged_games: 0,
            phase: DatabaseImportPhase::Reading,
        },
    );
    refresh(&fixture, visual);
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, _| {
            view.import_started = Some((
                generation,
                std::time::Instant::now() - std::time::Duration::from_secs(5),
            ));
            view.import_total_bytes = Some(10_000);
        });
    });
    draw(visual);
    fixture.state.borrow_mut().import_mut().finish(
        generation,
        Ok(DatabaseImportSummary {
            bytes_read: 100,
            games: 10,
            skipped_games: 0,
            damaged_games: 0,
        }),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-import-summary").is_some());

    let language = Language::English;
    let kib = super::format_database_labels::format_bytes(language, 512);
    assert!(kib.contains("0,5") || kib.contains("0.5"));
    let mib = super::format_database_labels::format_bytes(language, 2 * 1024 * 1024);
    assert!(mib.contains("2"));
    let seconds = super::format_database_labels::format_duration(
        language,
        std::time::Duration::from_secs(45),
    );
    assert!(seconds.contains("45"));
    let minutes = super::format_database_labels::format_duration(
        language,
        std::time::Duration::from_secs(125),
    );
    assert!(minutes.contains("2"));
    assert!(minutes.contains("5"));
}
