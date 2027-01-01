#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "each test drives several real key and mouse interactions in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Entity, ExternalPaths, FileDropEvent, Focusable, InputEvent, KeyDownEvent, Keystroke,
    Modifiers, TestAppContext, VisualTestContext,
};
use kingfisher_app::browse_databases::{
    DatabaseFile, DatabaseInfo, DatabaseLabels, ManageDatabasesError, ManageDatabasesState,
};
use kingfisher_app::create_database::CreateDatabaseRequest;
use kingfisher_app::export_games::{ExportGamesState, ExportProgress};
use kingfisher_app::import_games::{Damage, DamageKind, ImportPhase, ImportProgress};

use super::{
    BrowseDatabasesState, ManageDatabasesAccess, ManageDatabasesEvent, ManageDatabasesView,
};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

struct Fixture {
    view: Entity<ManageDatabasesView>,
    state: Rc<RefCell<BrowseDatabasesState>>,
    events: Rc<RefCell<Vec<ManageDatabasesEvent>>>,
}

fn file(path: &str) -> DatabaseFile {
    DatabaseFile {
        path: PathBuf::from(path),
        bytes: 2 * 1024 * 1024,
    }
}

fn info(title: &str, games: u64) -> DatabaseInfo {
    DatabaseInfo {
        title: title.into(),
        description: "Test".into(),
        games,
        players: 42,
        first_year: Some(2023),
        last_year: Some(2024),
    }
}

fn named(name: &str) -> DatabaseLabels {
    DatabaseLabels {
        name: name.into(),
        title: "Alpha".into(),
        description: "Test".into(),
    }
}

fn ready_state() -> BrowseDatabasesState {
    let mut catalog = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
    let generation = catalog.begin_list();
    assert!(catalog.finish_list(
        generation,
        Ok(vec![file("/tmp/db/a.duckdb"), file("/tmp/db/b.duckdb")])
    ));
    let first = catalog.next_inspection().expect("inspect a");
    catalog.finish_inspection(&first, Ok(info("Alpha", 10)));
    let second = catalog.next_inspection().expect("inspect b");
    catalog.finish_inspection(&second, Ok(info("Beta", 20)));
    BrowseDatabasesState {
        catalog,
        create: Default::default(),
        import: Default::default(),
        export: Default::default(),
        clean: Default::default(),
    }
}

fn open(
    cx: &mut TestAppContext,
    initial: BrowseDatabasesState,
) -> (Fixture, &mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let state = Rc::new(RefCell::new(initial));
    let reader = Rc::clone(&state);
    let access = ManageDatabasesAccess::new(move |_| Some(Arc::new(reader.borrow().clone())));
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

fn press_key(fixture: &Fixture, visual: &mut VisualTestContext, key: &str) {
    let event = key_event(key);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.on_game_key(&event, window, cx);
        });
    });
}

#[gpui::test]
async fn list_keys_mouse_select_open_and_toolbar_actions_work(cx: &mut TestAppContext) {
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
    fixture
        .state
        .borrow_mut()
        .catalog
        .select(std::path::Path::new("/tmp/db/b.duckdb"));
    refresh(&fixture, visual);
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, _| {
            view.selected_index = None;
        });
    });
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.focus_list(window, cx));
    });
    visual.simulate_keystrokes("down up other home end enter");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::OpenDatabase(PathBuf::from(
            "/tmp/db/b.duckdb"
        )))
    );

    fixture
        .state
        .borrow_mut()
        .catalog
        .select(std::path::Path::new("/tmp/db/a.duckdb"));
    refresh(&fixture, visual);
    for (id, expected) in [
        (
            "manage-open",
            ManageDatabasesEvent::OpenDatabase(PathBuf::from("/tmp/db/a.duckdb")),
        ),
        (
            "manage-import",
            ManageDatabasesEvent::Import(PathBuf::from("/tmp/db/a.duckdb")),
        ),
        (
            "manage-export",
            ManageDatabasesEvent::Export(PathBuf::from("/tmp/db/a.duckdb")),
        ),
        (
            "manage-rename",
            ManageDatabasesEvent::AskRename(PathBuf::from("/tmp/db/a.duckdb")),
        ),
        (
            "manage-remove",
            ManageDatabasesEvent::AskRemove(PathBuf::from("/tmp/db/a.duckdb")),
        ),
    ] {
        let button = visual.debug_bounds(id).expect("toolbar action");
        visual.simulate_click(button.center(), Modifiers::none());
        assert_eq!(fixture.events.borrow().last(), Some(&expected));
    }
    let refresh_button = visual.debug_bounds("manage-refresh").expect("refresh");
    visual.simulate_click(refresh_button.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::Refresh)
    );

    let events = fixture.events.borrow().len();
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, _| {
            let state = Arc::make_mut(view.state.as_mut().expect("catalog"));
            let listing = state.catalog.begin_list();
            assert!(state.catalog.finish_list(listing, Ok(Vec::new())));
        });
    });
    for id in [
        "manage-open",
        "manage-import",
        "manage-export",
        "manage-rename",
        "manage-remove",
    ] {
        let button = visual.debug_bounds(id).expect("disabled action");
        visual.simulate_click(button.center(), Modifiers::none());
    }
    assert_eq!(fixture.events.borrow().len(), events);
}

#[gpui::test]
async fn table_headers_align_with_cells_and_years_have_no_separators(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, ready_state());
    for (head, cell) in [
        ("manage-head-database", "manage-cell-0-0"),
        ("manage-head-size", "manage-cell-0-1"),
        ("manage-head-games", "manage-cell-0-2"),
        ("manage-head-players", "manage-cell-0-3"),
        ("manage-head-dates", "manage-cell-0-4"),
    ] {
        let head = visual.debug_bounds(head).expect("database head");
        let cell = visual.debug_bounds(cell).expect("database cell");
        assert_eq!(head.origin.x, cell.origin.x, "{head:?} vs {cell:?}");
        assert_eq!(head.size.width, cell.size.width, "{head:?} vs {cell:?}");
    }
    assert_eq!(
        super::render_database_entries::date_text(Language::English, Some(2023), Some(2024)),
        "2023–2024"
    );
}

#[gpui::test]
async fn new_database_dialog_opens_and_closes_with_escape(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, ready_state());
    assert!(visual.debug_bounds("manage-create-form").is_none());
    let open = visual
        .debug_bounds("manage-new-database")
        .expect("new database button");
    visual.simulate_click(open.center(), Modifiers::none());
    draw(visual);
    assert!(visual.debug_bounds("manage-create-form").is_some());
    let title = visual
        .debug_bounds("manage-create-title-field")
        .expect("title field");
    visual.simulate_click(title.center(), Modifiers::none());
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("manage-create-form").is_none());
}

#[gpui::test]
async fn escape_gives_up_editing_the_labels(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let path = std::path::Path::new("/tmp/db/a.duckdb");
    fixture.state.borrow_mut().catalog.select(path);
    fixture.state.borrow_mut().catalog.ask_rename(path);
    refresh(&fixture, visual);
    let save = visual.debug_bounds("manage-rename-save").expect("save");
    let title = gpui::point(
        save.center().x + gpui::px(200.0),
        save.origin.y - gpui::px(100.0),
    );
    visual.simulate_click(title, Modifiers::none());
    visual.simulate_keystrokes("escape");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRename)
    );
}

#[gpui::test]
async fn remove_question_and_rename_form_require_confirmation(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    fixture
        .state
        .borrow_mut()
        .catalog
        .select(std::path::Path::new("/tmp/db/a.duckdb"));
    fixture
        .state
        .borrow_mut()
        .catalog
        .ask_remove(std::path::Path::new("/tmp/db/a.duckdb"));
    refresh(&fixture, visual);
    let confirm = visual
        .debug_bounds("manage-remove-confirm")
        .expect("confirm remove");
    visual.simulate_click(confirm.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::ConfirmRemove)
    );
    fixture
        .state
        .borrow_mut()
        .catalog
        .ask_remove(std::path::Path::new("/tmp/db/a.duckdb"));
    refresh(&fixture, visual);
    let cancel = visual
        .debug_bounds("manage-remove-cancel")
        .expect("cancel remove");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRemove)
    );

    fixture
        .state
        .borrow_mut()
        .catalog
        .ask_rename(std::path::Path::new("/tmp/db/a.duckdb"));
    refresh(&fixture, visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.rename.focus(window, cx);
        });
    });
    visual.simulate_keystrokes("x");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::RenameEdited(DatabaseLabels {
            title: "Alphax".into(),
            ..named("a")
        }))
    );
    fixture.state.borrow_mut().catalog.edit_rename(named("CON"));
    assert!(
        fixture
            .state
            .borrow_mut()
            .catalog
            .confirm_rename()
            .is_none()
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-rename-problem").is_some());
    fixture
        .state
        .borrow_mut()
        .catalog
        .edit_rename(named("renamed"));
    refresh(&fixture, visual);
    let save = visual
        .debug_bounds("manage-rename-save")
        .expect("rename save");
    visual.simulate_click(save.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::ConfirmRename)
    );
    let job = fixture
        .state
        .borrow_mut()
        .catalog
        .confirm_rename()
        .expect("rename job");
    assert_eq!(job.rename.to, PathBuf::from("/tmp/db/renamed.duckdb"));
    fixture
        .state
        .borrow_mut()
        .catalog
        .finish_rename(&job, Ok(()));
    refresh(&fixture, visual);
    fixture
        .state
        .borrow_mut()
        .catalog
        .ask_rename(std::path::Path::new("/tmp/db/renamed.duckdb"));
    refresh(&fixture, visual);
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
async fn create_form_edit_submit_progress_result_and_error_render(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    assert!(visual.debug_bounds("manage-create-form").is_none());
    let open = visual
        .debug_bounds("manage-new-database")
        .expect("new database button");
    visual.simulate_click(open.center(), Modifiers::none());
    draw(visual);
    assert!(visual.debug_bounds("manage-create-form").is_some());
    let title = visual
        .debug_bounds("manage-create-title-field")
        .expect("title field");
    visual.simulate_click(title.center(), Modifiers::none());
    visual.simulate_input("My games");
    visual.run_until_parked();
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::EditCreate(CreateDatabaseRequest { title, target, .. }))
            if title == "My games" && target == std::path::Path::new("/tmp/db/my-games.duckdb")
    ));
    let path_field = visual
        .debug_bounds("manage-create-path-field")
        .expect("path field");
    visual.simulate_click(path_field.center(), Modifiers::none());
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("custom");
    visual.run_until_parked();
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::EditCreate(CreateDatabaseRequest { target, .. }))
            if target == std::path::Path::new("/tmp/db/custom.duckdb")
    ));
    let title = visual
        .debug_bounds("manage-create-title-field")
        .expect("title field");
    visual.simulate_click(title.center(), Modifiers::none());
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("Changed");
    visual.run_until_parked();
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::EditCreate(CreateDatabaseRequest { title, target, .. }))
            if title == "Changed" && target == std::path::Path::new("/tmp/db/custom.duckdb")
    ));
    let create = visual
        .debug_bounds("manage-create-submit")
        .expect("create button");
    visual.simulate_click(create.center(), Modifiers::none());
    visual.run_until_parked();
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::Create(CreateDatabaseRequest { title, .. }))
            if title == "Changed"
    ));

    let mut create_state = fixture.state.borrow().create.clone();
    create_state.edit(CreateDatabaseRequest {
        target: PathBuf::from("/tmp/db/new.duckdb"),
        title: "New".into(),
        description: String::new(),
    });
    let (generation, _) = create_state.begin();
    fixture.state.borrow_mut().create = create_state;
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-create-progress").is_some());
    let cancel = visual
        .debug_bounds("manage-cancel-create")
        .expect("cancel create");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelCreate)
    );
    fixture.state.borrow_mut().create.finish(
        generation,
        Ok(kingfisher_app::create_database::CreatedDatabase {
            path: PathBuf::from("/tmp/db/new.duckdb"),
            title: "New".into(),
            description: String::new(),
        }),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-create-progress").is_none());
    let mut failed = fixture.state.borrow().create.clone();
    let (generation, _) = failed.begin();
    failed.finish(
        generation,
        Err(kingfisher_app::create_database::CreateDatabaseError::Failed),
    );
    fixture.state.borrow_mut().create = failed;
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-create-error").is_some());
}

#[gpui::test]
async fn a_new_database_is_named_at_once_and_its_form_follows_the_language(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, ready_state());
    visual.simulate_accessibility_activation();
    let open = visual.debug_bounds("manage-new-database").expect("button");
    visual.simulate_click(open.center(), Modifiers::none());
    draw(visual);
    for (language, heading, placeholder) in [
        (Language::German, "Neue Datenbank", "Meine Partien"),
        (Language::English, "New database", "My games"),
    ] {
        visual.update(|window, cx| {
            language.apply(cx);
            window.refresh();
        });
        draw(visual);
        let tree = visual.update(|window, _| window.debug_a11y_tree_json());
        let tree = tree.expect("accessibility");
        assert!(tree.contains(heading), "{language:?}: {tree}");
        assert!(tree.contains(placeholder), "{language:?}: {tree}");
    }
    visual.simulate_input("Club");
    visual.run_until_parked();
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ManageDatabasesEvent::EditCreate(CreateDatabaseRequest { title, .. }))
            if title == "Club"
    ));
}

#[gpui::test]
async fn a_database_being_read_says_so_until_its_numbers_arrive(cx: &mut TestAppContext) {
    let mut state = ready_state();
    let mut catalog = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
    let generation = catalog.begin_list();
    assert!(catalog.finish_list(generation, Ok(vec![file("/tmp/db/club.duckdb")])));
    state.catalog = catalog;
    let (fixture, visual) = open(cx, state);
    visual.simulate_accessibility_activation();
    draw(visual);
    let tree = |visual: &mut VisualTestContext| {
        let tree = visual.update(|window, _| window.debug_a11y_tree_json());
        tree.expect("accessibility")
    };
    assert!(tree(visual).contains("club: reading…"));
    for result in [
        Err(ManageDatabasesError::NotFound(PathBuf::from("/tmp/db"))),
        Ok(info("Club", 10)),
    ] {
        let mut state = fixture.state.borrow().clone();
        let generation = state.catalog.begin_list();
        let files = vec![file("/tmp/db/club.duckdb")];
        assert!(state.catalog.finish_list(generation, Ok(files)));
        let inspection = state.catalog.next_inspection().expect("inspection");
        state.catalog.finish_inspection(&inspection, result);
        *fixture.state.borrow_mut() = state;
        refresh(&fixture, visual);
        assert!(!tree(visual).contains("reading…"));
    }
}

#[gpui::test]
async fn import_progress_cancel_damage_summary_and_error_render(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let request = kingfisher_app::import_games::ImportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        sources: Vec::new(),
    };
    let (generation, _) = fixture
        .state
        .borrow_mut()
        .import
        .begin(request, std::time::Instant::now());
    fixture.state.borrow_mut().import.apply_update(
        generation,
        kingfisher_app::import_games::ImportUpdate::Progress(ImportProgress {
            bytes_read: 100,
            bytes_total: 100,
            games: 10,
            damaged_games: 1,
            phase: ImportPhase::Reading,
        }),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-import-progress").is_some());
    let cancel = visual
        .debug_bounds("manage-cancel-import")
        .expect("cancel import");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelImport)
    );
    for (game, kind) in [
        (1, DamageKind::InvalidFen),
        (2, DamageKind::UnsupportedVariant),
        (3, DamageKind::IllegalMove),
        (4, DamageKind::UnterminatedComment),
        (5, DamageKind::TooLarge),
    ] {
        fixture.state.borrow_mut().import.apply_update(
            generation,
            kingfisher_app::import_games::ImportUpdate::Damaged(Damage {
                source: PathBuf::from("/tmp/a.pgn"),
                game,
                byte_offset: 10,
                kind,
            }),
        );
    }
    fixture.state.borrow_mut().import.apply_update(
        generation,
        kingfisher_app::import_games::ImportUpdate::Finished(Ok(
            kingfisher_app::import_games::ImportSummary {
                bytes_read: 100,
                games: 10,
                skipped_games: 1,
                damaged_games: 5,
            },
        )),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-import-summary").is_some());
    let mut failed = fixture.state.borrow().import.clone();
    let (generation, _) = failed.begin(
        kingfisher_app::import_games::ImportRequest {
            database: PathBuf::from("/tmp/db/a.duckdb"),
            sources: Vec::new(),
        },
        std::time::Instant::now(),
    );
    failed.apply_update(
        generation,
        kingfisher_app::import_games::ImportUpdate::Finished(Err(
            kingfisher_app::import_games::ImportGamesError::Cancelled,
        )),
    );
}

#[gpui::test]
async fn export_progress_cancel_done_and_error_render(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let request = kingfisher_app::export_games::ExportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        target: PathBuf::from("/tmp/games.pgn"),
        selection: kingfisher_app::export_games::ExportSelection::All,
    };
    let (generation, _) = fixture.state.borrow_mut().export.begin(request);
    fixture.state.borrow_mut().export.apply_update(
        generation,
        kingfisher_app::export_games::ExportUpdate::Progress(ExportProgress {
            games: 4,
            bytes: 4096,
        }),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-export-progress").is_some());
    let cancel = visual
        .debug_bounds("manage-cancel-export")
        .expect("cancel export");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelExport)
    );
    fixture.state.borrow_mut().export.apply_update(
        generation,
        kingfisher_app::export_games::ExportUpdate::Finished(Ok(
            kingfisher_app::export_games::ExportSummary {
                games: 4,
                bytes: 4096,
            },
        )),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-export-done").is_some());
    let mut failed: ExportGamesState = fixture.state.borrow().export.clone();
    let (generation, _) = failed.begin(kingfisher_app::export_games::ExportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        target: PathBuf::from("/tmp/games.pgn"),
        selection: kingfisher_app::export_games::ExportSelection::All,
    });
    failed.apply_update(
        generation,
        kingfisher_app::export_games::ExportUpdate::Finished(Err(
            kingfisher_app::export_games::ExportGamesError::Cancelled,
        )),
    );
}

#[gpui::test]
async fn empty_list_keys_variants_problems_and_catalogue_error_render(cx: &mut TestAppContext) {
    let mut empty = BrowseDatabasesState {
        catalog: ManageDatabasesState::new(PathBuf::from("/tmp/db")),
        create: Default::default(),
        import: Default::default(),
        export: Default::default(),
        clean: Default::default(),
    };
    let generation = empty.catalog.begin_list();
    empty.catalog.finish_list(generation, Ok(vec![]));
    let (fixture, visual) = open(cx, empty);
    assert!(visual.debug_bounds("manage-empty").is_some());
    press_key(&fixture, visual, "down");
    press_key(&fixture, visual, "enter");

    let mut varied = ready_state();
    let generation = varied.catalog.begin_list();
    varied.catalog.finish_list(
        generation,
        Ok(vec![
            DatabaseFile {
                path: PathBuf::from("/tmp/db/same.duckdb"),
                bytes: 512,
            },
            DatabaseFile {
                path: PathBuf::from("/tmp/db/first.duckdb"),
                bytes: 2048,
            },
            DatabaseFile {
                path: PathBuf::from("/tmp/db/none.duckdb"),
                bytes: 2048,
            },
            DatabaseFile {
                path: PathBuf::from("/tmp/db/bad.duckdb"),
                bytes: 10,
            },
            DatabaseFile {
                path: PathBuf::from("/tmp/db/pending.duckdb"),
                bytes: 10,
            },
        ]),
    );
    varied
        .catalog
        .select(std::path::Path::new("/tmp/db/bad.duckdb"));
    let same = varied.catalog.next_inspection().expect("same");
    varied.catalog.finish_inspection(
        &same,
        Ok(DatabaseInfo {
            title: String::new(),
            description: String::new(),
            games: 1,
            players: 1,
            first_year: Some(2024),
            last_year: Some(2024),
        }),
    );
    let first = varied.catalog.next_inspection().expect("first");
    varied.catalog.finish_inspection(
        &first,
        Ok(DatabaseInfo {
            title: "First".into(),
            description: String::new(),
            games: 2,
            players: 2,
            first_year: Some(2023),
            last_year: None,
        }),
    );
    let none = varied.catalog.next_inspection().expect("none");
    varied.catalog.finish_inspection(
        &none,
        Ok(DatabaseInfo {
            title: "None".into(),
            description: String::new(),
            games: 3,
            players: 3,
            first_year: None,
            last_year: None,
        }),
    );
    let bad = varied.catalog.next_inspection().expect("bad");
    varied.catalog.finish_inspection(
        &bad,
        Err(ManageDatabasesError::DatabaseUnreadable {
            path: PathBuf::from("/tmp/db/bad.duckdb"),
            reason: "older".into(),
        }),
    );
    *fixture.state.borrow_mut() = varied;
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-row-3").is_some());
    assert!(visual.debug_bounds("manage-row-4").is_some());
    assert!(visual.debug_bounds("manage-create-error").is_none());
    press_key(&fixture, visual, "enter");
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

    let mut errored = ready_state();
    let generation = errored.catalog.begin_list();
    errored.catalog.finish_list(
        generation,
        Err(ManageDatabasesError::FolderUnreadable(PathBuf::from(
            "/tmp/db",
        ))),
    );
    *fixture.state.borrow_mut() = errored;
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
async fn dropped_files_and_missing_state_are_handled(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let mut paths = ExternalPaths(Default::default());
    paths.0.push(PathBuf::from("/tmp/dropped.pgn"));
    let page = visual.debug_bounds("manage-databases-view").expect("page");
    visual.update(|window, cx| {
        window.dispatch_event(
            FileDropEvent::Entered {
                position: page.center(),
                paths,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            FileDropEvent::Submit {
                position: page.center(),
            }
            .to_platform_input(),
            cx,
        );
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
async fn catalogue_access_hands_out_shared_state(cx: &mut TestAppContext) {
    let shared = Arc::new(ready_state());
    let held = Arc::clone(&shared);
    let access = ManageDatabasesAccess::new(move |_| Some(Arc::clone(&held)));
    let first = cx.update(|cx| access.read(cx).expect("state"));
    let second = cx.update(|cx| access.read(cx).expect("state"));
    assert!(Arc::ptr_eq(&first, &shared));
    assert!(Arc::ptr_eq(&second, &shared));
}

#[gpui::test]
async fn cancel_events_without_handler_are_ignored(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    fixture.view.update(visual, |view, _| view.handler = None);
    let mut state = fixture.state.borrow().clone();
    let (generation, _) = state.import.begin(
        kingfisher_app::import_games::ImportRequest {
            database: PathBuf::from("/tmp/db/a.duckdb"),
            sources: Vec::new(),
        },
        std::time::Instant::now(),
    );
    *fixture.state.borrow_mut() = state;
    refresh(&fixture, visual);
    let cancel = visual
        .debug_bounds("manage-cancel-import")
        .expect("cancel import");
    visual.simulate_click(cancel.center(), Modifiers::none());
    let mut state = fixture.state.borrow().clone();
    let _ = generation;
    let (generation, _) = state
        .export
        .begin(kingfisher_app::export_games::ExportRequest {
            database: PathBuf::from("/tmp/db/a.duckdb"),
            target: PathBuf::from("/tmp/a.pgn"),
            selection: kingfisher_app::export_games::ExportSelection::All,
        });
    let _ = generation;
    *fixture.state.borrow_mut() = state;
    refresh(&fixture, visual);
    let cancel = visual
        .debug_bounds("manage-cancel-export")
        .expect("cancel export");
    visual.simulate_click(cancel.center(), Modifiers::none());
}
