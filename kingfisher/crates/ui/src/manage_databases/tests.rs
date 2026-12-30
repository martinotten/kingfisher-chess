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
    Entity, ExternalPaths, FileDropEvent, InputEvent, Modifiers, TestAppContext, VisualTestContext,
};
use kingfisher_app::create_database::CreateDatabaseRequest;
use kingfisher_app::import_games::{
    Damage, DamageKind, ImportEvent, ImportPhase, ImportProgress, ImportRequest, ImportSummary,
    ImportUpdate,
};
use kingfisher_app::manage_databases::{DatabaseEntry, ManageDatabasesState};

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

    let refresh_button = visual
        .debug_bounds("manage-refresh")
        .expect("refresh button");
    visual.simulate_click(refresh_button.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::Refresh)
    );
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
        Some(ManageDatabasesEvent::EditCreate(CreateDatabaseRequest { title, .. })) if title == "My games"
    ));
    let create = visual
        .debug_bounds("manage-create-submit")
        .expect("create button");
    visual.simulate_click(create.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::Create)
    );

    let request = ImportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        sources: vec![PathBuf::from("/tmp/a.pgn")],
    };
    let (generation, _) = fixture.state.borrow_mut().import_mut().begin(request);
    let progress = ImportProgress {
        bytes_read: 100,
        games: 10,
        damaged_games: 1,
        phase: ImportPhase::Reading,
    };
    fixture
        .state
        .borrow_mut()
        .import_mut()
        .apply_update(generation, ImportUpdate::Progress(progress));
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-import-progress").is_some());
    let cancel = visual
        .debug_bounds("manage-cancel-import")
        .expect("cancel import");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ManageDatabasesEvent::CancelRunning)
    );
    let damage = Damage {
        source: PathBuf::from("/tmp/a.pgn"),
        game: 2,
        byte_offset: 10,
        kind: DamageKind::IllegalMove,
    };
    fixture
        .state
        .borrow_mut()
        .import_mut()
        .apply_update(generation, ImportUpdate::Damaged(damage));
    fixture.state.borrow_mut().import_mut().apply_update(
        generation,
        ImportUpdate::Finished(Ok(ImportSummary {
            bytes_read: 100,
            games: 10,
            skipped_games: 1,
            damaged_games: 1,
        })),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("manage-import-summary").is_some());
    let _ = ImportEvent::Progress(progress);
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
