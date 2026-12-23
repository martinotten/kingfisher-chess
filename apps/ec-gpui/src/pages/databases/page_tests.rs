//! Renders the states of the Databases page and its dialogs from in-memory
//! data.

use super::tests::{click_id, open_workspace};
use super::*;
use gpui::{MouseButton, TestAppContext, VisualTestContext, size};

pub(super) type Ui<'a> = (Entity<Workspace>, &'a mut VisualTestContext);

/// A tall window, so that no control is clipped by a scroll container.
fn open_tall<'a>(cx: &'a mut TestAppContext, profile: &Path) -> Ui<'a> {
    let (workspace, cx) = open_workspace(cx, profile);
    cx.simulate_resize(size(px(1500.), px(1800.)));
    workspace.update(cx, |view, _| {
        view.databases.service = Arc::new(DatabaseService::without_extension());
        // Drops the listing started by `open_workspace`.
        view.databases.list_generation += 1;
        view.databases.list_loading = false;
    });
    (workspace, cx)
}

pub(super) fn update(ui: &mut Ui, change: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
    ui.0.update(ui.1, |view, cx| {
        change(view, cx);
        cx.notify();
    });
    ui.1.run_until_parked();
}

pub(super) fn check<T>(ui: &Ui, read: impl FnOnce(&Workspace) -> T) -> T {
    ui.0.read_with(ui.1, |view, _| read(view))
}

#[track_caller]
pub(super) fn expect(ui: &mut Ui, shown: &[&'static str], hidden: &[&'static str]) {
    for id in shown {
        assert!(ui.1.debug_bounds(id).is_some(), "{id} should be shown");
    }
    for id in hidden {
        assert!(ui.1.debug_bounds(id).is_none(), "{id} should be hidden");
    }
}

fn entry(dir: &Path, name: &str, managed: bool, needs_conversion: Option<bool>) -> DatabaseEntry {
    DatabaseEntry {
        path: dir.join("databases").join(name),
        info: needs_conversion.map(|needs_conversion| DatabaseInfo {
            needs_conversion,
            title: format!("Title {name}"),
            description: String::new(),
            player_count: 4,
            event_count: 2,
            game_count: 1234,
            storage_size: 2048,
            filename: name.into(),
        }),
        error: "cannot open".into(),
        managed,
    }
}

fn entries(dir: &Path) -> Vec<DatabaseEntry> {
    vec![
        entry(dir, "club.duckdb", true, Some(false)),
        entry(dir, "other.duckdb", true, Some(false)),
        entry(dir, "shared.duckdb", false, Some(false)),
        entry(dir, "old.db3", true, Some(true)),
        entry(dir, "broken.duckdb", true, None),
    ]
}

fn game(id: i32, white: &str, black: &str) -> NormalizedGame {
    NormalizedGame {
        id,
        fen: DEFAULT_FEN.into(),
        event: "Open".into(),
        site: "Lisboa".into(),
        date: Some("2026.01.10".into()),
        time: None,
        round: Some("3".into()),
        white: white.into(),
        white_elo: Some(2800),
        black: black.into(),
        black_elo: None,
        result: Outcome::WhiteWin,
        ply_count: Some(2),
        moves: "1. e4 e5".into(),
        time_control: None,
        other: None,
    }
}

pub(super) fn games(count: i32) -> Vec<NormalizedGame> {
    (1..=count).map(|id| game(id, "Carlsen", "")).collect()
}

pub(super) fn open_list<'a>(cx: &'a mut TestAppContext, dir: &Path) -> Ui<'a> {
    let mut ui = open_tall(cx, dir);
    update(&mut ui, |view, _| {
        view.page = Page::Databases;
        view.databases.entries = entries(dir);
    });
    ui
}

const WRITE_CONTROLS: [&str; 5] = [
    "db-save-info",
    "db-merge",
    "db-remove-dups",
    "db-remove-empty",
    "db-compact",
];
const READY_CONTROLS: [&str; 5] = [
    "db-reference",
    "db-explore",
    "db-add-games",
    "db-export",
    "db-delete",
];

#[gpui::test]
fn details_panel_offers_the_controls_of_each_database_state(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_list(cx, profile.path());
    let ui = &mut ui;
    expect(ui, &["db-card-club.duckdb", "db-card-broken.duckdb"], &[]);
    expect(ui, &[], &WRITE_CONTROLS);
    expect(ui, &[], &READY_CONTROLS);

    click_id(ui.1, "db-card-club.duckdb");
    expect(ui, &WRITE_CONTROLS, &["db-convert-legacy"]);
    expect(ui, &READY_CONTROLS, &[]);
    click_id(ui.1, "db-card-shared.duckdb");
    expect(ui, &READY_CONTROLS, &WRITE_CONTROLS);
    click_id(ui.1, "db-card-old.db3");
    expect(ui, &["db-convert-legacy"], &READY_CONTROLS);
    click_id(ui.1, "db-card-broken.duckdb");
    expect(ui, &[], &READY_CONTROLS);
    expect(ui, &[], &["db-convert-legacy"]);

    // The switch marks the selected database as reference and clears it.
    click_id(ui.1, "db-card-other.duckdb");
    click_id(ui.1, "db-reference");
    let reference = check(ui, |view| view.databases.reference.clone());
    assert_eq!(
        reference,
        check(ui, |view| view.databases.selected.clone()),
        "the selected database is the reference"
    );
    assert!(reference.is_some());
    click_id(ui.1, "db-reference");
    assert_eq!(check(ui, |view| view.databases.reference.clone()), None);

    // A search without hits is not the "no databases installed" state.
    update(ui, |view, cx| {
        let search = view.databases.search.clone();
        search.update(cx, |field, cx| field.set_text("nothing".into(), cx));
    });
    expect(ui, &[], &["db-card-club.duckdb"]);
}

#[gpui::test]
fn double_click_opens_only_ready_databases(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let ui = open_list(cx, profile.path());
    for (card, page) in [
        ("db-card-old.db3", Page::Databases),
        ("db-card-club.duckdb", Page::DatabaseView),
    ] {
        let position = ui.1.debug_bounds(card).unwrap().center();
        for click_count in [1, 2] {
            ui.1.simulate_event(gpui::MouseDownEvent {
                position,
                click_count,
                button: MouseButton::Left,
                ..Default::default()
            });
            ui.1.simulate_event(gpui::MouseUpEvent {
                position,
                click_count,
                button: MouseButton::Left,
                ..Default::default()
            });
        }
        assert!(check(&ui, |view| view.page == page), "after {card}");
    }
}

#[gpui::test]
fn delete_dialog_and_running_job_controls(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_list(cx, profile.path());
    let ui = &mut ui;
    click_id(ui.1, "db-card-club.duckdb");
    click_id(ui.1, "db-delete");
    expect(ui, &["db-delete-dialog"], &[]);
    click_id(ui.1, "db-cancel-delete");
    expect(ui, &[], &["db-delete-dialog", "db-job-cancel"]);
    click_id(ui.1, "db-delete");
    click_id(ui.1, "db-confirm-delete");
    expect(ui, &[], &["db-delete-dialog"]);

    update(ui, |view, _| {
        view.databases.error.clear();
        view.databases.message = "Imported".into();
        view.databases.job = Some(DatabaseJob {
            id: 1,
            kind: JobKind::Import {
                dest: PathBuf::from("club.duckdb"),
            },
            label: "club.pgn".into(),
            cancel: CancelToken::new(),
            cancelling: false,
            progress_games: 1200,
            progress_elapsed: 2000,
            progress_name: None,
            _temp_dir: None,
        });
    });
    expect(ui, &["db-job-cancel"], &["db-dialog-cancel-job"]);
    // Neither a conversion nor an import can start while a job is running.
    click_id(ui.1, "db-card-old.db3");
    click_id(ui.1, "db-convert-legacy");
    assert!(check(ui, |view| {
        let databases = &view.databases;
        databases.error.is_empty() && databases.job.as_ref().is_some_and(|job| job.id == 1)
    }));
    click_id(ui.1, "db-add");
    expect(ui, &[], &["db-add-dialog"]);
    update(ui, |view, _| view.databases.add_open = true);
    expect(ui, &["db-dialog-cancel-job"], &["db-add-retry"]);
    click_id(ui.1, "db-dialog-cancel-job");
    assert!(check(ui, |view| {
        let job = view.databases.job.as_ref().unwrap();
        job.cancelling && job.cancel.is_cancelled()
    }));
}

#[gpui::test]
fn add_dialog_switches_between_web_import_and_open(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_list(cx, profile.path());
    let ui = &mut ui;
    update(ui, |view, _| {
        view.databases.add_open = true;
        view.databases.catalog_loading = true;
    });
    expect(ui, &["db-add-dialog"], &["db-install-0", "db-add-error"]);
    update(ui, |view, _| {
        view.databases.catalog_loading = false;
        view.databases.catalog_error = "offline".into();
        view.databases.catalog_entries = ["", "All games"]
            .into_iter()
            .map(|description| DatabaseCatalogEntry {
                title: "Catalog".into(),
                description: description.into(),
                game_count: 10,
                player_count: 5,
                storage_size: 100,
                download_link: None,
            })
            .collect();
        let errors = &mut view.databases.download_errors;
        errors.insert(1, "checksum mismatch".into());
    });
    expect(ui, &["db-install-0", "db-install-1", "db-add-error"], &[]);

    click_id(ui.1, "db-add-tab-import");
    expect(ui, &["db-add-files", "db-convert"], &["db-install-0"]);
    click_id(ui.1, "db-convert");
    assert_eq!(
        check(ui, |view| view.databases.add_error.clone()),
        t("Name is required")
    );
    update(ui, |view, _| {
        view.databases.add_files = vec!["/games/a.pgn".into(), "/games/b.pgn".into()];
    });
    expect(ui, &["db-add-files", "db-add-cancel"], &["db-open-file"]);

    click_id(ui.1, "db-add-tab-open");
    update(ui, |view, _| view.databases.add_error = "bad file".into());
    expect(ui, &["db-open-file"], &["db-convert"]);
    click_id(ui.1, "db-open-cancel");
    expect(ui, &[], &["db-add-dialog"]);
}
