//! Drives the requests, filters and paging of the analysis-board Database
//! panel. SQL macros stand in for the AIX extension, so that the local
//! position queries run on every platform.

use super::page_tests::{Ui, check, expect, games, open_list, update};
use super::panel_explorer::{ExplorerKey, PanelExplorerError};
use super::panel_stats::{format_count, openings_total};
use super::tests::{click_id, set_database_panel_tree, setup_explorer_backend, wait_until};
use super::view_tests::open_panel;
use super::*;
use crate::catalog::test_support::{MockReply, TestHttp};
use gpui::TestAppContext;

const START: &str = "1. e4 e5 *";

/// Imports `count` games and defines the functions of the AIX extension so
/// that every game matches every position.
fn import_games(path: &Path, count: usize) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let pgn = path.with_extension("pgn");
    let text: String = (1..=count)
        .map(|id| {
            format!("[White \"White {id}\"]\n[Black \"Black\"]\n[Result \"1-0\"]\n\n1. e4 1-0\n\n")
        })
        .collect();
    std::fs::write(&pgn, text).unwrap();
    let service = DatabaseService::without_extension();
    let import = service.db.convert_pgn(
        vec![pgn],
        path.to_path_buf(),
        None,
        "Club".into(),
        None,
        Arc::new(ec_db::NoopProgressSink),
        CancelToken::new(),
    );
    service.runtime.block_on(import).unwrap();
    drop(service);
    duckdb::Connection::open(path)
        .unwrap()
        .execute_batch(
            "CREATE MACRO matches_fen(m, target, start_fen) AS true;
             CREATE MACRO next_move_at_fen(m, target, start_fen) AS 'e2e4';",
        )
        .unwrap();
}

/// The panel with `club.duckdb` as reference, before its first request.
fn open_local<'a>(cx: &'a mut TestAppContext, dir: &Path) -> Ui<'a> {
    let mut ui = open_list(cx, dir);
    let service = DatabaseService::from_parts(DbService::default(), Some("macros".into()), None);
    update(&mut ui, |view, _| {
        view.databases.service = Arc::new(service);
        view.databases.reference = Some(view.databases.entries[0].path.clone());
    });
    ui
}

pub(super) fn panel<T>(ui: &Ui, read: impl FnOnce(&DatabasePanelState) -> T) -> T {
    check(ui, |view| read(&view.databases.panel))
}

pub(super) fn wait(ui: &mut Ui, done: impl Fn(&DatabasePanelState) -> bool) {
    wait_until(ui.1, &ui.0, |view, _| done(&view.databases.panel));
}

pub(super) fn set_field(
    ui: &mut Ui,
    field: impl FnOnce(&PanelOptionFields) -> &Entity<TextField>,
    text: &str,
) {
    update(ui, |view, cx| {
        let field = field(&view.databases.panel_fields).clone();
        field.update(cx, |field, cx| field.set_text(text.into(), cx));
        view.database_panel_option_fields_changed(cx);
    });
}

#[gpui::test]
fn local_stats_and_games_are_queried_once_per_position(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    import_games(&profile.path().join("databases/club.duckdb"), 25);
    let mut ui = open_local(cx, profile.path());
    let ui = &mut ui;
    set_database_panel_tree(&ui.0, ui.1, START);
    wait(ui, |panel| panel.stats_done.is_some());
    panel(ui, |panel| {
        assert_eq!(panel.stats_error, None);
        assert_eq!(panel.stats.len(), 1);
        assert_eq!((panel.stats[0].total, panel.stats[0].white), (25, 25));
        assert!(!panel.loading_stats && panel.cancel.is_none());
        assert_eq!(panel.games_done, None, "only the visible tab is queried");
    });
    expect(ui, &["db-panel-opening-0", "db-panel-stats-total"], &[]);

    // A further sync of the same position starts nothing.
    let generation = panel(ui, |panel| panel.generation);
    update(ui, |view, cx| view.sync_database_panel(cx));
    assert_eq!(panel(ui, |panel| panel.generation), generation);

    click_id(ui.1, "db-panel-tab-games");
    assert_eq!(
        check(ui, |view| view.databases.panel.tab),
        DbPanelTab::Games
    );
    wait(ui, |panel| panel.games_done.is_some());
    panel(ui, |panel| {
        assert_eq!(panel.games_error, None);
        assert_eq!((panel.games.len(), panel.games_count), (20, Some(25)));
    });
    expect(ui, &["db-panel-game-19"], &["db-panel-game-20"]);
    click_id(ui.1, "db-panel-prev");
    assert_eq!(panel(ui, |panel| panel.games_page), 1);
    click_id(ui.1, "db-panel-next");
    wait(ui, |panel| panel.games_done.is_some());
    assert_eq!(
        panel(ui, |panel| (panel.games_page, panel.games.len())),
        (2, 5)
    );
    click_id(ui.1, "db-panel-next");
    assert_eq!(panel(ui, |panel| panel.games_page), 2);
    expect(ui, &["db-panel-game-4"], &["db-panel-game-5"]);

    // Another position discards the results and is queried after a pause.
    set_database_panel_tree(&ui.0, ui.1, "1. d4 d5 *");
    update(ui, |view, cx| {
        let doc = view.documents[view.game].clone();
        doc.update(cx, |doc, _| select_mainline_end(&mut doc.tree));
        view.sync_database_panel(cx);
        let panel = &view.databases.panel;
        assert!(panel.games.is_empty() && panel.games_done.is_none());
        assert_eq!((panel.games_page, panel.loading_games), (1, false));
    });
    wait(ui, |panel| panel.games_done.is_some());
    assert_eq!(panel(ui, |panel| panel.games.len()), 20);

    // Opening a row shows the game in a new tab.
    let tabs = check(ui, |view| view.documents.len());
    click_id(ui.1, "db-panel-game-1");
    assert_eq!(check(ui, |view| view.documents.len()), tabs + 1);
    assert_eq!(panel(ui, |panel| panel.selected_game), None);
}

#[gpui::test]
fn local_filters_are_validated_and_kept_per_document(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    import_games(&profile.path().join("databases/club.duckdb"), 2);
    let mut ui = open_local(cx, profile.path());
    let ui = &mut ui;
    set_database_panel_tree(&ui.0, ui.1, START);
    wait(ui, |panel| panel.stats_done.is_some());
    let invalid = |label: &str| format!("{}: {label}", t("Invalid ELO range"));

    set_field(ui, |fields| &fields.local_elo1_min, "abc");
    let error = panel(ui, |panel| panel.stats_error.clone());
    assert_eq!(error, Some(invalid(t("Min ELO"))));
    assert!(!panel(ui, |panel| panel.loading_stats));
    update(ui, |view, cx| {
        view.database_panel_tab(DbPanelTab::Games, cx)
    });
    let error = panel(ui, |panel| panel.games_error.clone());
    assert_eq!(error, Some(invalid(t("Min ELO"))));
    set_field(ui, |fields| &fields.local_elo1_min, "");
    set_field(ui, |fields| &fields.local_player1, "White 2");
    wait(ui, |panel| panel.games_done.is_some());
    assert_eq!(panel(ui, |panel| panel.games.len()), 1);

    // The options tab edits the same filters and stores them in the document.
    click_id(ui.1, "db-panel-tab-options");
    click_id(ui.1, "db-panel-local-sides-any");
    click_id(ui.1, "db-panel-local-result-draw");
    let local = check(ui, |view| view.databases.panel.local.clone());
    assert_eq!(local.player1, "White 2");
    assert!(local.sides == Sides::Any);
    assert_eq!(local.outcome.as_deref(), Some("1/2-1/2"));
    let stored = ui.0.read_with(ui.1, |view, cx| {
        view.documents[view.game].read(cx).database_local.clone()
    });
    assert_eq!(stored, local);
    assert_eq!(panel(ui, |panel| panel.games_done.clone()), None);
    click_id(ui.1, "db-panel-tab-games");
    wait(ui, |panel| panel.games_done.is_some());
    assert_eq!(panel(ui, |panel| panel.games.len()), 0);
    click_id(ui.1, "db-panel-tab-options");
    click_id(ui.1, "db-panel-local-result-any");
    assert_eq!(panel(ui, |panel| panel.local.outcome.clone()), None);

    // The document wins over the panel, for example after switching tabs.
    update(ui, |view, cx| {
        let doc = view.documents[view.game].clone();
        doc.update(cx, |doc, _| {
            doc.database_local = LocalPanelOptions::default();
            doc.database_tab = DbPanelTab::Stats;
        });
        view.sync_database_panel(cx);
        let player1 = view.databases.panel_fields.local_player1.clone();
        assert_eq!(player1.read(cx).text(), "");
    });
    assert!(panel(ui, |panel| panel.tab == DbPanelTab::Stats));
}

#[gpui::test]
fn local_requests_are_cancelled_and_report_errors(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    // The file exists but its functions are missing.
    let mut ui = open_local(cx, profile.path());
    let ui = &mut ui;
    set_database_panel_tree(&ui.0, ui.1, START);
    wait(ui, |panel| panel.stats_done.is_some());
    assert!(panel(ui, |panel| panel.stats_error.is_some()));
    update(ui, |view, cx| {
        view.database_panel_tab(DbPanelTab::Games, cx)
    });
    wait(ui, |panel| panel.games_done.is_some());
    assert!(panel(ui, |panel| panel.games_error.is_some()));

    // Leaving the page cancels the running request; its result is dropped.
    for tab in [DbPanelTab::Stats, DbPanelTab::Games] {
        update(ui, |view, cx| {
            view.database_panel_tab(tab, cx);
            view.databases_cancel_panel();
            view.sync_database_panel(cx);
            let panel = &view.databases.panel;
            assert_eq!(panel.loading_stats, tab == DbPanelTab::Stats);
            assert_eq!(panel.loading_games, tab == DbPanelTab::Games);
            let token = panel.cancel.clone().unwrap();
            view.page = Page::Databases;
            view.sync_database_panel(cx);
            let panel = &view.databases.panel;
            assert!(token.is_cancelled() && panel.cancel.is_none());
            assert!(!panel.loading_stats && !panel.loading_games);
        });
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(5));
            ui.1.executor().advance_clock(Duration::from_millis(20));
            ui.1.run_until_parked();
        }
        let done = panel(ui, |panel| {
            (panel.stats_done.is_some(), panel.games_done.is_some())
        });
        assert_eq!(done, (false, false));
        update(ui, |view, _| view.page = Page::Board);
    }
}

#[gpui::test]
fn explorer_games_are_paged_selected_and_opened(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_panel(cx, profile.path());
    let ui = &mut ui;
    let http = TestHttp::new(vec![MockReply::json(serde_json::json!({
        "white": 0, "draws": 0, "black": 0, "moves": [], "topGames": []
    }))]);
    setup_explorer_backend(&ui.0, ui.1, profile.path(), http, Some("token"));
    click_id(ui.1, "db-panel-source-lichess");
    wait(ui, |panel| panel.explorer_done_key.is_some());
    click_id(ui.1, "db-panel-tab-games");
    expect(ui, &["db-panel-games"], &["db-panel-game-0"]);
    update(ui, |view, _| {
        let mut games = games(23);
        games[0].white_elo = Some(0);
        games[0].black_elo = Some(0);
        games[21].white = " ".into();
        games[21].moves = "1. Ke5 *".into();
        games[22].ply_count = None;
        view.databases.panel.explorer_games = games;
    });
    expect(ui, &["db-panel-game-19"], &["db-panel-game-20"]);
    click_id(ui.1, "db-panel-next");
    expect(ui, &["db-panel-game-2"], &["db-panel-game-3"]);
    let tabs = check(ui, |view| view.documents.len());
    update(ui, |view, cx| {
        view.database_panel_page(2, cx);
        view.database_panel_select_game(1, cx);
        let panel = &view.databases.panel;
        assert_eq!(
            (panel.selected_game, panel.selected_game_id),
            (Some(1), Some(22))
        );
        view.database_panel_select_game(7, cx);
        assert_eq!(view.databases.panel.selected_game, Some(1));
        view.database_panel_open_game(7, cx);
        view.database_panel_open_game(1, cx);
    });
    let error = check(ui, |view| view.databases.error.clone());
    assert!(error.starts_with(t("Could not load game")), "{error}");
    assert_eq!(check(ui, |view| view.documents.len()), tabs);
    expect(ui, &["db-panel-game-2"], &[]);
    update(ui, |view, cx| {
        view.databases.panel.explorer_games_page = 1;
        view.databases.panel.explorer_games = games(1);
        view.database_panel_open_game(0, cx);
    });
    let (count, title) = ui.0.read_with(ui.1, |view, cx| {
        let doc = view.documents[view.game].read(cx);
        (view.documents.len(), doc.custom_title.clone())
    });
    assert_eq!((count, title.as_deref()), (tabs + 1, Some("Carlsen - ?")));
}

#[gpui::test]
fn masters_are_requested_and_warnings_link_to_the_setup_pages(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_panel(cx, profile.path());
    let ui = &mut ui;
    update(ui, |view, cx| view.database_set_reference(None, cx));
    for (source, link, page) in [
        ("db-panel-source-local", "db-panel-add", Page::Databases),
        (
            "db-panel-source-masters",
            "db-panel-auth-link",
            Page::Accounts,
        ),
    ] {
        click_id(ui.1, source);
        click_id(ui.1, link);
        assert!(check(ui, |view| view.page == page), "{link}");
        update(ui, |view, cx| {
            view.page = Page::Board;
            view.sync_database_panel(cx);
        });
    }

    let http = TestHttp::new(vec![MockReply::json(serde_json::json!({
        "white": 1, "draws": 0, "black": 1, "topGames": [],
        "moves": [
            {"uci": "d2d4", "san": "d4", "white": 1, "draws": 0, "black": 0, "averageRating": 1},
            {"uci": "*", "san": "*", "white": 0, "draws": 0, "black": 0, "averageRating": 1}
        ]
    }))]);
    setup_explorer_backend(&ui.0, ui.1, profile.path(), http.clone(), Some("token"));
    update(ui, |view, cx| view.sync_database_panel(cx));
    wait(ui, |panel| panel.explorer_done_key.is_some());
    assert_eq!(panel(ui, |panel| panel.explorer_error.clone()), None);
    assert_eq!(panel(ui, |panel| panel.explorer_openings.len()), 2);
    let requests = http.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].url.contains("/masters"), "{}", requests[0].url);
    expect(ui, &["db-panel-opening-0", "db-panel-opening-1"], &[]);
}

#[test]
fn an_empty_explorer_result_counts_zero_games() {
    let panel = DatabasePanelState {
        source: DbPanelSource::LichessAll,
        ..Default::default()
    };
    assert_eq!(format_count(panel.match_count()), "0");
    assert_eq!(format_count(openings_total(&[]).total), "0");
}

#[test]
fn cancelled_explorer_results_are_requested_again() {
    let key = ExplorerKey {
        source: DbPanelSource::LichessAll,
        fen: DEFAULT_FEN.into(),
        lichess: None,
        masters: None,
    };
    let mut panel = DatabasePanelState {
        explorer_loading: true,
        explorer_attempt_key: Some(key.clone()),
        ..Default::default()
    };
    let cancelled = || Err(PanelExplorerError::Cancelled);
    assert!(!panel.finish_explorer(1, key.clone(), cancelled()));
    assert!(panel.explorer_loading, "a stale result changes nothing");
    assert!(panel.finish_explorer(0, key, cancelled()));
    assert!(!panel.explorer_loading);
    assert_eq!(panel.explorer_attempt_key, None);
    assert_eq!(
        (panel.explorer_done_key, panel.explorer_error),
        (None, None)
    );
}
