//! Renders the page of an opened database and the analysis-board Database
//! panel from in-memory data, and moves through their lists by keyboard.

use super::page_tests::{Ui, check, expect, games, open_list, update};
use super::panel_state::PANEL_DEBOUNCE_MS;
use super::tests::{click_id, set_database_panel_tree};
use super::*;
use ec_db::PositionStats;
use gpui::TestAppContext;

fn key(ui: &mut Ui, key: &str) -> bool {
    ui.0.update(ui.1, |view, cx| view.databases_key(key, cx))
}

pub(super) fn open_view<'a>(cx: &'a mut TestAppContext, dir: &Path, tab: DbTab) -> Ui<'a> {
    let mut ui = open_list(cx, dir);
    update(&mut ui, |view, _| {
        let path = view.databases.entries[0].path.clone();
        let mut state = DatabaseViewState::new(path, "Club".into(), true);
        state.tab = tab;
        state.games = games(3);
        state.players = ["Carlsen", "Caruana"]
            .into_iter()
            .map(|name| Player {
                name: Some(name.into()),
                ..Default::default()
            })
            .collect();
        state.tournaments = ["Alpha", "Beta"]
            .into_iter()
            .map(|name| Event {
                name: Some(name.into()),
                games_count: 12,
            })
            .collect();
        view.databases.view = Some(state);
        view.page = Page::DatabaseView;
    });
    ui
}

pub(super) fn view_state(view: &mut Workspace) -> &mut DatabaseViewState {
    view.databases.view.as_mut().unwrap()
}

#[gpui::test]
fn collection_and_delete_game_dialogs(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Games);
    let ui = &mut ui;
    let other = profile.path().join("databases/other.duckdb");
    let destination: &'static str =
        Box::leak(format!("db-copy-dest-{}", other.display()).into_boxed_str());
    click_id(ui.1, "db-game-check-1");
    click_id(ui.1, "db-copy-selection");
    expect(ui, &["db-collection-dialog", destination], &[]);
    expect(ui, &[], &["db-copy-new-path"]);
    // Confirming without a destination keeps the dialog open.
    click_id(ui.1, "db-collection-confirm");
    expect(ui, &["db-collection-dialog"], &[]);
    click_id(ui.1, destination);
    assert_eq!(
        check(ui, |view| {
            let dialog = view.databases.collection_dialog.as_ref().unwrap();
            dialog.destination.clone()
        }),
        Some(other)
    );
    update(ui, |view, cx| {
        view.database_copy_dialog_mode(true, cx);
        let dialog = view.databases.collection_dialog.as_mut().unwrap();
        dialog.error = "exists".into();
    });
    expect(ui, &["db-copy-new-path"], &[destination]);
    update(ui, |view, cx| {
        view.databases.entries.truncate(1);
        view.database_copy_dialog_mode(false, cx);
    });
    expect(ui, &["db-collection-dialog"], &[destination]);
    click_id(ui.1, "db-collection-cancel");
    expect(ui, &[], &["db-collection-dialog"]);

    click_id(ui.1, "db-delete-selection");
    expect(ui, &["db-collection-dialog"], &["db-copy-new-path"]);
    click_id(ui.1, "db-collection-confirm");
    expect(ui, &[], &["db-collection-dialog"]);

    click_id(ui.1, "db-game-row-0");
    for button in ["db-cancel-delete-game", "db-confirm-delete-game"] {
        click_id(ui.1, "db-delete-game");
        expect(ui, &["db-delete-game-dialog"], &[]);
        click_id(ui.1, button);
        expect(ui, &[], &["db-delete-game-dialog"]);
    }

    update(ui, |view, _| view.databases.view = None);
    expect(ui, &["database-view-page"], &["db-tab-games"]);
}

#[gpui::test]
fn tournament_preview_pages_games_and_ranks_players(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Tournaments);
    let ui = &mut ui;
    expect(ui, &["db-tournament-row-1"], &["db-tournament-game-1"]);
    update(ui, |view, _| {
        let state = view_state(view);
        state.selected_tournament_name = Some("Alpha".into());
        state.tournament_games = games(12);
    });
    expect(
        ui,
        &["db-tournament-game-1", "db-tournament-game-10"],
        &["db-tournament-game-11"],
    );
    update(ui, |view, cx| view.database_tournament_page(2, cx));
    expect(
        ui,
        &["db-tournament-game-11", "db-tournament-game-12"],
        &["db-tournament-game-10"],
    );
    // A page beyond the end shows the last one.
    update(ui, |view, cx| view.database_tournament_page(9, cx));
    expect(ui, &["db-tournament-game-12"], &["db-tournament-game-10"]);

    update(ui, |view, cx| {
        view.database_tournament_tab(TournamentTab::Leaderboard, cx);
    });
    expect(ui, &[], &["db-tournament-game-12"]);
    update(ui, |view, cx| {
        view.database_tournament_tab(TournamentTab::Games, cx);
        view_state(view).tournament_games_loading = true;
    });
    expect(ui, &[], &["db-tournament-game-12"]);
    update(ui, |view, _| {
        let state = view_state(view);
        state.tournament_games_loading = false;
        state.tournament_games_error = "locked".into();
    });
    expect(ui, &[], &["db-tournament-game-12"]);
}

pub(super) fn open_panel<'a>(cx: &'a mut TestAppContext, dir: &Path) -> Ui<'a> {
    let ui = open_list(cx, dir);
    set_database_panel_tree(&ui.0, ui.1, "1. e4 e5 *");
    ui.1.executor()
        .advance_clock(Duration::from_millis(2 * PANEL_DEBOUNCE_MS));
    ui.1.run_until_parked();
    ui
}

#[gpui::test]
fn board_panel_shows_the_state_of_each_source_and_tab(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_panel(cx, profile.path());
    let ui = &mut ui;
    expect(ui, &["db-panel-no-database"], &["db-panel-stats"]);

    // Choosing a reference in the dropdown closes it.
    click_id(ui.1, "db-panel-reference-select");
    expect(ui, &["db-panel-reference-list", "db-panel-ref-2"], &[]);
    expect(ui, &[], &["db-panel-ref-3"]);
    click_id(ui.1, "db-panel-ref-1");
    expect(
        ui,
        &[],
        &["db-panel-reference-list", "db-panel-no-database"],
    );
    let reference = profile.path().join("databases/other.duckdb");
    assert_eq!(
        check(ui, |view| view.databases.panel.reference.clone()),
        Some(reference)
    );

    update(ui, |view, _| {
        let panel = &mut view.databases.panel;
        assert!(panel.stats_error.take().is_some());
        panel.games_error = None;
        panel.loading_stats = true;
    });
    expect(ui, &["db-panel-loader"], &["db-panel-stats"]);
    update(ui, |view, _| {
        let panel = &mut view.databases.panel;
        panel.loading_stats = false;
        panel.stats = vec![PositionStats {
            move_: "e4".into(),
            white: 3,
            draw: 2,
            black: 1,
            total: 6,
        }];
        panel.games = games(2);
        panel.games_count = Some(45);
        panel.games_page = 2;
    });
    expect(ui, &["db-panel-opening-0", "db-panel-stats-total"], &[]);
    update(ui, |view, _| {
        view.databases.panel.tab = DbPanelTab::Games;
    });
    expect(
        ui,
        &["db-panel-game-1", "db-panel-next"],
        &["db-panel-stats"],
    );
    click_id(ui.1, "db-panel-tab-options");
    expect(ui, &["db-panel-local-sides-any"], &["db-panel-games"]);

    // Explorer sources need a Lichess token.
    click_id(ui.1, "db-panel-source-masters");
    expect(ui, &["db-panel-auth-warning"], &["db-panel-options"]);
    expect(ui, &[], &["db-panel-reference-select"]);
}

#[gpui::test]
fn keys_move_the_selection_and_open_it(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Players);
    let ui = &mut ui;
    let player = |ui: &Ui| {
        check(ui, |view| {
            view.databases.view.as_ref().unwrap().selected_player
        })
    };
    assert!(key(ui, "up"));
    assert_eq!(player(ui), None);
    for expected in [0, 1, 1] {
        assert!(key(ui, "down"));
        assert_eq!(player(ui), Some(expected));
    }
    assert!(key(ui, "up"));
    assert_eq!(player(ui), Some(0));
    assert!(key(ui, "enter"));
    assert!(!key(ui, "x"));

    update(ui, |view, _| view_state(view).tab = DbTab::Tournaments);
    assert!(key(ui, "down"));
    assert_eq!(
        check(ui, |view| {
            view.databases.view.as_ref().unwrap().selected_tournament
        }),
        Some(0)
    );
    update(ui, |view, _| view_state(view).tournaments.clear());
    assert!(!key(ui, "down"));

    update(ui, |view, _| view_state(view).tab = DbTab::Games);
    assert!(key(ui, "enter"));
    assert!(check(ui, |view| view.page == Page::DatabaseView));
    assert!(key(ui, "down"));
    assert!(key(ui, "enter"));
    assert!(check(ui, |view| view.page == Page::Board));
}

#[gpui::test]
fn keys_on_the_list_and_the_board_panel(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_panel(cx, profile.path());
    let ui = &mut ui;
    assert!(!key(ui, "down"), "the panel only has rows on its Games tab");
    update(ui, |view, _| {
        view.databases.panel.tab = DbPanelTab::Games;
    });
    assert!(!key(ui, "down"), "no games");
    update(ui, |view, _| view.databases.panel.games = games(2));
    assert!(!key(ui, "enter"), "no selection");
    assert!(!key(ui, "x"));
    for expected in [0, 1, 1] {
        assert!(key(ui, "down"));
        let selected = check(ui, |view| view.databases.panel.selected_game);
        assert_eq!(selected, Some(expected));
    }
    assert!(key(ui, "enter"));

    update(ui, |view, _| view.page = Page::Databases);
    let selected = |ui: &Ui| {
        check(ui, |view| {
            let selected = view.databases.selected.as_ref()?;
            let name = selected.file_name()?;
            Some(name.to_string_lossy().into_owned())
        })
    };
    assert!(key(ui, "up"));
    assert_eq!(selected(ui), None);
    assert!(!key(ui, "enter"));
    for expected in ["club.duckdb", "other.duckdb", "shared.duckdb", "old.db3"] {
        assert!(key(ui, "down"));
        assert_eq!(selected(ui).as_deref(), Some(expected));
    }
    assert!(!key(ui, "enter"), "a legacy database can't be opened");
    assert!(key(ui, "up"));
    assert_eq!(selected(ui).as_deref(), Some("shared.duckdb"));
    update(ui, |view, _| view.databases.add_open = true);
    assert!(!key(ui, "down"), "a dialog takes the keys");
    update(ui, |view, _| view.databases.add_open = false);
    assert!(key(ui, "enter"));
    assert!(check(ui, |view| view.page == Page::DatabaseView));
}
