//! Drives the games list of an opened database: filters, sorting and the
//! actions on selected games.

use super::page_tests::{Ui, check, expect, update};
use super::tests::click_id;
use super::view_tests::{open_view, view_state};
use super::*;
use gpui::{TestAppContext, point};

/// Drops the running query, whose file does not exist.
fn settle(ui: &mut Ui) {
    update(ui, |view, _| {
        let state = view_state(view);
        state.games_generation += 1;
        state.games_loading = false;
        state.games_error.clear();
    });
}

fn state<T>(ui: &Ui, read: impl FnOnce(&DatabaseViewState) -> T) -> T {
    check(ui, |view| read(view.databases.view.as_ref().unwrap()))
}

#[gpui::test]
fn active_filters_are_summarized(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Games);
    let ui = &mut ui;
    expect(ui, &["db-games-filters"], &["db-filter-summary"]);
    let fields: [fn(&GameFilterFields) -> &Entity<TextField>; 9] = [
        |fields| &fields.player1,
        |fields| &fields.player2,
        |fields| &fields.elo1_min,
        |fields| &fields.elo1_max,
        |fields| &fields.elo2_min,
        |fields| &fields.elo2_max,
        |fields| &fields.event,
        |fields| &fields.from,
        |fields| &fields.to,
    ];
    // Each field alone, then all of them.
    for (index, field) in fields.into_iter().enumerate() {
        update(ui, |view, cx| {
            let field = field(&view.databases.game_filter_fields).clone();
            field.update(cx, |field, cx| field.set_text(format!(" {index} "), cx));
        });
        expect(ui, &["db-filter-summary"], &[]);
        update(ui, |view, cx| {
            let field = field(&view.databases.game_filter_fields).clone();
            field.update(cx, |field, cx| field.set_text(" ".into(), cx));
        });
        expect(ui, &[], &["db-filter-summary"]);
    }
    update(ui, |view, cx| {
        for field in fields {
            let field = field(&view.databases.game_filter_fields).clone();
            field.update(cx, |field, cx| field.set_text("2000".into(), cx));
        }
    });
    click_id(ui.1, "db-filters-toggle");
    for _ in 0..3 {
        click_id(ui.1, "db-filter-sides");
        settle(ui);
        expect(ui, &["db-filter-summary"], &[]);
    }
    assert!(state(ui, |state| state.filter_sides == Sides::WhiteBlack));
    let mut results = Vec::new();
    for _ in 0..4 {
        click_id(ui.1, "db-filter-result");
        settle(ui);
        expect(ui, &["db-filter-summary"], &[]);
        results.push(state(ui, |state| state.filter_outcome.clone()));
    }
    let results: Vec<_> = results.iter().map(Option::as_deref).collect();
    assert_eq!(results, [Some("1-0"), Some("0-1"), Some("1/2-1/2"), None]);
    click_id(ui.1, "db-clear-filters");
    settle(ui);
    expect(ui, &["db-games-filters-body"], &["db-filter-summary"]);
}

#[gpui::test]
fn header_cells_sort_the_games(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Games);
    let ui = &mut ui;
    let row = ui.1.debug_bounds("db-game-row-0").unwrap();
    let mut sorts = Vec::new();
    for step in 0..40 {
        let x = row.left() + row.size.width * ((step as f32 + 0.5) / 40.);
        let header = point(x, row.top() - px(16.));
        ui.1.simulate_click(header, Default::default());
        ui.1.run_until_parked();
        settle(ui);
        let sort = state(ui, |state| state.games_sort.clone());
        if sorts.last() != Some(&sort) {
            expect(ui, &["db-game-row-2"], &[]);
            sorts.push(sort);
        }
    }
    use GameSort::{BlackElo, Date, PlyCount, WhiteElo};
    let found = sorts.iter().position(|sort| *sort == WhiteElo).unwrap();
    assert!(sorts[found..] == [WhiteElo, BlackElo, Date, PlyCount]);
}

#[gpui::test]
fn selected_games_offer_their_actions(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Games);
    let ui = &mut ui;
    let actions = [
        "db-clear-selection",
        "db-export-selection",
        "db-copy-selection",
        "db-delete-selection",
    ];
    expect(ui, &["db-select-all"], &actions);
    click_id(ui.1, "db-game-check-2");
    expect(ui, &actions, &[]);
    click_id(ui.1, "db-export-selection");
    assert!(ui.1.did_prompt_for_new_path());
    click_id(ui.1, "db-clear-selection");
    expect(ui, &[], &actions);
    click_id(ui.1, "db-select-all");
    expect(ui, &["db-select-all"], &actions);
}

#[gpui::test]
fn an_empty_list_explains_itself(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Games);
    let ui = &mut ui;
    update(ui, |view, _| {
        let state = view_state(view);
        state.games_count = Some(1234);
        state.games_page = 2;
        state.games_error = "locked".into();
    });
    expect(ui, &["db-game-row-0", "db-page-next"], &[]);
    update(ui, |view, _| {
        let state = view_state(view);
        state.games.clear();
        state.games_count = None;
        state.games_loading = true;
    });
    expect(ui, &["db-games-filters"], &["db-game-row-0"]);
    settle(ui);
    expect(ui, &["db-games-filters"], &["db-game-row-0"]);
}

#[gpui::test]
fn position_buttons_open_the_board_and_the_advanced_search(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_view(cx, profile.path(), DbTab::Games);
    let ui = &mut ui;
    // The board stays hidden together with the filters.
    update(ui, |view, cx| view.database_toggle_position_editor(cx));
    expect(ui, &[], &["db-position-editor", "db-clear-position"]);
    click_id(ui.1, "db-filters-toggle");
    click_id(ui.1, "db-position-start");
    let text = ui.0.read_with(ui.1, |view, cx| {
        view.databases.game_filter_fields.position.read(cx).text()
    });
    assert!(text.starts_with("rnbqkbnr/pppppppp/8"), "{text}");
    click_id(ui.1, "db-apply-filters");
    settle(ui);
    expect(ui, &["db-clear-position", "db-filter-summary"], &[]);
    click_id(ui.1, "db-advanced-search");
    expect(ui, &["scoutfish-modal"], &["db-scoutfish-active"]);
}
