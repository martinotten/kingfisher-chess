//! Edits, stores and reloads the explorer options of the Database panel.

use super::explorer_mock::MockExplorerHttp;
use super::page_tests::{Ui, check, expect, open_list, update};
use super::panel_state::{PANEL_OPTIONS_FILE, PANEL_OPTIONS_VERSION};
use super::panel_tests::{panel, set_field, wait};
use super::tests::{click_id, setup_explorer_backend};
use super::view_tests::open_panel;
use super::*;
use crate::catalog::test_support::TestHttp;
use chrono::NaiveDate;
use ec_accounts::{LichessGameSpeed, LichessRating, PlayerColor};
use gpui::TestAppContext;

/// The panel with an explorer that is set up but has no network access.
fn open_offline<'a>(cx: &'a mut TestAppContext, dir: &Path) -> Ui<'a> {
    let mut ui = open_panel(cx, dir);
    setup_explorer_backend(&ui.0, ui.1, dir, TestHttp::new(vec![]), Some("token"));
    update(&mut ui, |view, cx| {
        view.databases.profile_dir = Some(dir.to_path_buf());
        view.set_database_network_enabled(false, cx);
        view.set_database_network_enabled(false, cx);
    });
    ui
}

fn options(ui: &Ui) -> StoredPanelOptions {
    check(ui, |view| view.databases.panel_options.clone())
}

fn first_of(year: i32, month: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, 1)
}

#[gpui::test]
fn lichess_choices_reload_the_explorer(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_offline(cx, profile.path());
    let ui = &mut ui;
    click_id(ui.1, "db-panel-source-lichess");
    click_id(ui.1, "db-panel-tab-options");
    let attempts = panel(ui, |panel| panel.explorer_generation);
    for chip in [
        "db-panel-speed-bullet",
        "db-panel-rating-2500",
        "db-panel-color-black",
    ] {
        click_id(ui.1, chip);
    }
    let lichess = options(ui).lichess;
    assert_eq!(lichess.color, Some(PlayerColor::Black));
    click_id(ui.1, "db-panel-color-black");
    assert_eq!(panel(ui, |panel| panel.explorer_generation), attempts + 3);
    click_id(ui.1, "db-panel-color-white");
    click_id(ui.1, "db-panel-speed-bullet");
    click_id(ui.1, "db-panel-rating-2500");
    // The last speed can't be removed.
    update(ui, |view, cx| {
        let only = vec![LichessGameSpeed::Rapid];
        view.databases.panel_options.lichess.speeds = Some(only.clone());
        view.database_panel_toggle_speed(LichessGameSpeed::Rapid, cx);
        assert_eq!(view.databases.panel_options.lichess.speeds, Some(only));
        let only = vec![LichessRating::R2000];
        view.databases.panel_options.lichess.ratings = Some(only.clone());
        view.database_panel_toggle_rating(LichessRating::R2000, cx);
        assert_eq!(view.databases.panel_options.lichess.ratings, Some(only));
    });
    expect(ui, &["db-panel-speed-rapid"], &[]);
}

#[gpui::test]
fn lichess_dates_and_player_are_applied_when_complete(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_offline(cx, profile.path());
    let ui = &mut ui;
    click_id(ui.1, "db-panel-source-lichess");
    click_id(ui.1, "db-panel-tab-options");
    // Unfinished dates are ignored, empty ones clear the filter.
    for (text, since) in [
        ("2020/02", first_of(2020, 2)),
        ("2020-", first_of(2020, 2)),
        ("1900-01", first_of(2020, 2)),
        ("2020-1-2-3", first_of(2020, 2)),
        ("2021-03-15", NaiveDate::from_ymd_opt(2021, 3, 15)),
        ("", None),
    ] {
        set_field(ui, |fields| &fields.lichess_since, text);
        assert_eq!(options(ui).lichess.since, since, "{text}");
        set_field(ui, |fields| &fields.lichess_until, text);
        assert_eq!(options(ui).lichess.until, since, "{text}");
    }
    set_field(ui, |fields| &fields.lichess_player, "bob");
    assert_eq!(options(ui).lichess.player.as_deref(), Some("bob"));
    click_id(ui.1, "db-panel-tab-stats");
    wait(ui, |panel| panel.explorer_done_key.is_some());
    set_field(ui, |fields| &fields.lichess_player, "");
    assert_eq!(options(ui).lichess.player, None);
}

#[gpui::test]
fn masters_years_and_network_access_reload_the_explorer(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_offline(cx, profile.path());
    let ui = &mut ui;
    click_id(ui.1, "db-panel-source-masters");
    click_id(ui.1, "db-panel-tab-options");
    expect(ui, &["db-panel-options"], &["db-panel-speed-rapid"]);
    for (text, since) in [
        ("2021", first_of(2021, 1)),
        ("202", first_of(2021, 1)),
        ("1900", first_of(2021, 1)),
        ("", None),
    ] {
        set_field(ui, |fields| &fields.masters_since, text);
        assert_eq!(options(ui).masters.since, since, "{text}");
        set_field(ui, |fields| &fields.masters_until, text);
        assert_eq!(options(ui).masters.until, since, "{text}");
    }
    click_id(ui.1, "db-panel-tab-games");
    wait(ui, |panel| panel.explorer_done_key.is_some());
    // Turning the network off reports it without a request.
    update(ui, |view, cx| {
        view.set_database_network_enabled(true, cx);
        assert!(view.databases.panel.explorer_loading);
        view.databases_cancel_panel();
        assert_eq!(view.databases.panel.explorer_attempt_key, None);
        view.set_database_network_enabled(false, cx);
        let panel = &view.databases.panel;
        assert!(panel.explorer_error.is_some() && !panel.explorer_loading);
        assert!(panel.explorer_done_key.is_some());
    });
    expect(ui, &["db-panel"], &["db-panel-games"]);
}

#[gpui::test]
fn unusable_option_files_fall_back_to_the_defaults(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_list(cx, profile.path());
    let ui = &mut ui;
    let file = profile.path().join(PANEL_OPTIONS_FILE);
    let invalid = t("Database settings invalid");
    for (content, error) in [
        ("{", invalid),
        ("{\"version\": 99}", invalid),
        ("{\"lichess\": {\"speeds\": [], \"ratings\": []}}", ""),
        ("{\"version\": 0}", ""),
    ] {
        std::fs::write(&file, content).unwrap();
        update(ui, |view, cx| {
            view.databases.error.clear();
            view.databases.panel_options.lichess.player = Some("old".into());
            view.load_database_panel_options_from_dir(profile.path(), cx);
        });
        let (message, options) = check(ui, |view| {
            let databases = &view.databases;
            (databases.error.clone(), databases.panel_options.clone())
        });
        assert!(message.starts_with(error), "{content}: {message}");
        assert_eq!(message.is_empty(), error.is_empty(), "{content}: {message}");
        assert_eq!(options.lichess.player, None, "{content}");
        assert_eq!(options.lichess.color, Some(PlayerColor::White), "{content}");
        assert_eq!(options.version, PANEL_OPTIONS_VERSION);
    }

    // A directory in place of the file can be neither read nor replaced.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    update(ui, |view, cx| {
        view.databases.error.clear();
        view.load_database_panel_options_from_dir(profile.path(), cx);
        let expected = t("Database storage error");
        assert!(view.databases.error.starts_with(expected));
        view.databases.error.clear();
        view.databases.profile_dir = Some(profile.path().to_path_buf());
        view.persist_database_panel_options();
        assert!(view.databases.error.starts_with(expected));
        view.databases.error.clear();
        view.databases.profile_dir = None;
        view.persist_database_panel_options();
        assert_eq!(view.databases.error, "");
    });
}

#[cfg(debug_assertions)]
#[test]
fn explorer_mock_answers_from_files() {
    let dir = tempfile::tempdir().unwrap();
    let mock = MockExplorerHttp {
        dir: dir.path().to_path_buf(),
    };
    let body = |url: &str| {
        let (status, _, body) = mock.reply(url);
        (status, String::from_utf8(body).unwrap())
    };
    let (lichess, masters) = ("https://x/lichess?fen=1", "https://x/masters?fen=1");
    let game = "https://x/game/export/abcd1234efgh";
    assert_eq!(body(lichess).0, 404);
    assert_eq!(body(game).0, 404);
    for (file, url) in [
        ("explorer.json", lichess),
        ("explorer.json", masters),
        ("lichess.json", lichess),
        ("masters.json", masters),
        ("game.pgn", game),
        ("abcd1234.pgn", game),
    ] {
        std::fs::write(dir.path().join(file), file).unwrap();
        assert_eq!(body(url), (200, file.to_string()));
    }
}
