//! The databases page and the explorer panel in the window.

use gpui::InputEvent;
use kingfisher_app::browse_databases::DatabaseLabels;
use kingfisher_app::clean_database::CleanDatabaseError;
use kingfisher_app::edit_game::GameOrigin;
use kingfisher_app::explore_position::PositionStats;
use kingfisher_app::find_games::{GameId, GameRow};
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::parse_game;

use super::store_databases::default_info;
use super::*;
use crate::browse_databases::ManageDatabasesEvent;

use super::{Harness, click_debug, draw, open_workspace, pump_ui, settle, workspace_click};

fn game_row(id: u64, white: &str, black: &str) -> GameRow {
    GameRow {
        id: GameId(id),
        white: Some(white.into()),
        white_rating: Some(2500),
        white_title: None,
        black: Some(black.into()),
        black_rating: Some(2400),
        black_title: None,
        event: Some("Test Open".into()),
        site: None,
        round: None,
        date: Some("2024.01.01".into()),
        result: Outcome::WhiteWins,
        time_control: None,
        ply_count: 2,
        matched_ply: None,
    }
}

pub(super) fn seeded_harness() -> (Harness, PathBuf) {
    let harness = Harness::new();
    let path = harness.dir.join("databases").join("games.duckdb");
    harness.databases.add_database(
        path.clone(),
        default_info("Games", 2),
        vec![
            game_row(7, "Magnus", "Hikaru"),
            game_row(8, "Fabiano", "Ding"),
        ],
    );
    harness
        .databases
        .set_tree(path.clone(), 7, parse_game("1. e4 e5 *").tree);
    (harness, path)
}

fn double_click(visual: &mut gpui::VisualTestContext, bounds: gpui::Bounds<gpui::Pixels>) {
    visual.update(|window, cx| {
        window.dispatch_event(
            gpui::MouseDownEvent {
                position: bounds.center(),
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
                position: bounds.center(),
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: 2,
            }
            .to_platform_input(),
            cx,
        );
    });
    visual.run_until_parked();
}

#[gpui::test]
async fn databases_page_opens_find_games_and_returns_preserving_state(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("manage-databases-view").is_some());
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-games-view").is_some());
    assert!(visual.debug_bounds("find-game-row-0").is_some());
    click_debug(&mut visual, "find-tab-players");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-player-row-0").is_some());
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    draw(&mut visual);
    assert!(visual.debug_bounds("find-games-view").is_some());
    let tab = workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases
            .find
            .state
            .as_ref()
            .map(|state| state.tab())
            .unwrap_or(kingfisher_app::find_games::FindGamesTab::Games)
    });
    assert_eq!(tab, kingfisher_app::find_games::FindGamesTab::Players);
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| {
            ws.databases.explorer.database.clone()
        }),
        Some(database)
    );
    click_debug(&mut visual, "find-back");
    draw(&mut visual);
    assert!(visual.debug_bounds("manage-databases-view").is_some());
}

#[gpui::test]
async fn open_game_makes_a_selected_database_tab_and_saves_as_pgn(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let row = visual.debug_bounds("find-game-row-0").expect("row");
    double_click(&mut visual, row);
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let target = harness.dir.join("saved.pgn");
    let origin_ok = workspace_click(&handle, &mut visual, |ws, _| {
        let tab = ws.tabs.active_tab().expect("active");
        let game = tab.content().as_game().expect("game");
        game.origin()
            == &GameOrigin::Database(kingfisher_app::edit_game::DatabasePlace {
                path: database.clone(),
                game_id: 7,
            })
    });
    assert!(origin_ok);
    harness.prompts.push_new_path(Ok(Some(target.clone())));
    visual.simulate_keystrokes("ctrl-shift-s");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    assert!(
        harness
            .fs
            .text(&target)
            .is_some_and(|text| text.contains("e4"))
    );
    let still_database = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .is_some_and(|game| matches!(game.origin(), GameOrigin::File(_)))
    });
    assert!(still_database, "saved copy becomes a PGN file tab");
}

#[gpui::test]
async fn explorer_follows_visible_position_plays_moves_and_remembers_database(
    cx: &mut TestAppContext,
) {
    let (harness, _database) = seeded_harness();
    let stats = PositionStats {
        total: 5,
        moves: vec![kingfisher_app::explore_position::MoveStats {
            chess_move: "e2e4"
                .parse::<shakmaty::uci::UciMove>()
                .expect("uci")
                .to_move(&shakmaty::Chess::new())
                .expect("move"),
            san: "e4".into(),
            games: 5,
            white_wins: 3,
            draws: 1,
            black_wins: 1,
            average_rating: Some(2400.0),
            last_year: Some(2024),
        }],
    };
    harness.databases.push_explore(Ok(stats));
    harness.databases.push_explore(Ok(PositionStats::default()));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let row = visual.debug_bounds("find-game-row-0").expect("row");
    double_click(&mut visual, row);
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    let before = harness.databases.explore_requests().len();
    click_debug(&mut visual, "game-panel-tab-explorer");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("explore-position-view").is_some());
    assert_eq!(harness.databases.explore_requests().len(), before + 1);
    visual
        .executor()
        .advance_clock(crate::explore_position::UPDATE_DELAY);
    visual.run_until_parked();
    draw(&mut visual);
    let move_row = visual.debug_bounds("explore-move-0").expect("move row");
    visual.simulate_click(move_row.center(), Modifiers::none());
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    let moved = workspace_click(&handle, &mut visual, |ws, _| {
        let game = ws.tabs.active_tab().and_then(|tab| tab.content().as_game());
        game.is_some_and(|game| game.selected() != game.tree().root())
    });
    assert!(moved);
    // Hidden panel does not search when the board moves.
    click_debug(&mut visual, "game-panel-tab-moves");
    draw(&mut visual);
    let after_hide = harness.databases.explore_requests().len();
    visual.simulate_keystrokes("right");
    settle(&mut visual, &harness);
    assert_eq!(harness.databases.explore_requests().len(), after_hide);
}

#[gpui::test]
async fn explorer_uses_remembered_database_after_restart(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| {
            ws.databases.explorer.database.clone()
        }),
        Some(database.clone())
    );
    let restarted = harness.restarted();
    let (_handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &restarted);
    draw(&mut visual);
    click_debug(&mut visual, "game-panel-tab-explorer");
    settle(&mut visual, &restarted);
    pump_ui(&mut visual);
    assert_eq!(restarted.databases.explore_requests(), vec![database]);
}

#[gpui::test]
async fn import_runs_across_pages_and_quit_asks_while_it_runs(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let pgn = harness.dir.join("import.pgn");
    harness.fs.put(&pgn, "[White \"A\"]\n\n1. e4 *\n");
    harness.prompts.push_paths(Ok(Some(vec![pgn.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-import");
    pump_ui(&mut visual);
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.browse.state.import.is_running()
    }));
    click_debug(&mut visual, "sidebar-board");
    draw(&mut visual);
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.browse.state.import.is_running()
    }));
    visual.simulate_close();
    visual.run_until_parked();
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    assert_eq!(
        harness.databases.import_calls(),
        vec![(database, vec![pgn])]
    );
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.browse.state.import.summary().is_some()
    }));
}

/// Opens the page and selects the first database of the list.
fn select_first_database(visual: &mut VisualTestContext, harness: &Harness) {
    visual.simulate_keystrokes("ctrl-shift-d");
    settle(visual, harness);
    draw(visual);
    click_debug(visual, "manage-row-0");
    settle(visual, harness);
    draw(visual);
}

fn loaded_players(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) -> Vec<String> {
    workspace_click(handle, visual, |ws, _| {
        let state = ws.databases.find.state.as_ref().expect("open database");
        state
            .rows()
            .filter_map(|row| row.white.as_deref().map(str::to_owned))
            .collect()
    })
}

fn explorer_database(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
) -> Option<PathBuf> {
    workspace_click(handle, visual, |ws, _| {
        ws.databases.explorer.database.clone()
    })
}

#[gpui::test]
async fn a_new_database_is_created_and_listed(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("ctrl-shift-d");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("manage-row-0").is_none());
    click_debug(&mut visual, "manage-new-database");
    draw(&mut visual);
    click_debug(&mut visual, "manage-create-title-field");
    visual.simulate_input("Club games");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let created = harness.databases.create_calls();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].title, "Club games");
    assert_eq!(
        created[0].target.parent(),
        Some(harness.dir.join("databases").as_path())
    );
    assert!(visual.debug_bounds("manage-row-0").is_some());
    assert!(visual.debug_bounds("manage-create-form").is_none());
    // The new database is chosen and has the keyboard: Enter opens it.
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-games-view").is_some());
}

#[gpui::test]
async fn all_games_are_exported_to_the_chosen_file(cx: &mut TestAppContext) {
    let (harness, _database) = seeded_harness();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    let target = harness.dir.join("export.pgn");
    harness.prompts.push_new_path(Ok(Some(target.clone())));
    click_debug(&mut visual, "manage-export");
    settle(&mut visual, &harness);
    let files = harness.databases.export_files();
    let text = String::from_utf8(files[&target].clone()).expect("text");
    assert!(text.contains("1. e4"), "{text}");
}

#[gpui::test]
async fn files_dropped_during_an_import_do_not_stop_it(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (first, second) = (harness.path("first.pgn"), harness.path("second.pgn"));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    for path in [&first, &second] {
        workspace_click(&handle, &mut visual, |ws, cx| {
            ws.import_dropped(vec![path.clone()], cx);
        });
    }
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("An import is already running."));
    settle(&mut visual, &harness);
    assert_eq!(harness.databases.import_calls(), [(database, vec![first])]);
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.browse.state.import.summary().is_some()
    }));
}

#[gpui::test]
async fn imported_games_appear_in_the_open_search_and_the_explorer(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    assert_eq!(loaded_players(&handle, &mut visual), ["Magnus", "Fabiano"]);
    draw(&mut visual);
    // The explorer of a game shows the start position before the import.
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "game-panel-tab-explorer");
    settle(&mut visual, &harness);
    let before = harness.databases.explore_requests().len();
    harness
        .databases
        .add_row(&database, game_row(9, "Vincent", "Praggnanandhaa"));
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.start_database_import(database.clone(), vec![PathBuf::from("/new.pgn")], cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        loaded_players(&handle, &mut visual),
        ["Magnus", "Fabiano", "Vincent"]
    );
    assert_eq!(harness.databases.explore_requests().len(), before + 1);
}

#[gpui::test]
async fn quitting_during_an_import_still_asks_about_unsaved_games(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let path = prepare_single(&harness, "unsaved.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.start_database_import(database, vec![PathBuf::from("/new.pgn")], cx);
    });
    assert!(!visual.simulate_close());
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-quit_database");
    draw(&mut visual);
    assert!(
        visual.debug_bounds("decision-dialog").is_none(),
        "waits until the import has cleaned up"
    );
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(
        harness.databases.import_calls().is_empty(),
        "cancelled in time"
    );
    assert!(visual.debug_bounds("dialog-choice-save_all").is_some());
    click_debug(&mut visual, "dialog-choice-discard_all");
    settle(&mut visual, &harness);
    assert!(handle.root(cx).is_err(), "the window is closed");
}

#[gpui::test]
async fn the_explorer_follows_a_renamed_database_and_forgets_a_removed_one(
    cx: &mut TestAppContext,
) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    assert_eq!(
        explorer_database(&handle, &mut visual),
        Some(database.clone())
    );
    let renamed = database.with_file_name("better.duckdb");
    let better = DatabaseLabels {
        name: "better".into(),
        ..DatabaseLabels::default()
    };
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.show_database_catalogue(cx);
        ws.on_manage_databases_event(ManageDatabasesEvent::AskRename(database), cx);
        ws.on_manage_databases_event(ManageDatabasesEvent::RenameEdited(better), cx);
        ws.on_manage_databases_event(ManageDatabasesEvent::ConfirmRename, cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        explorer_database(&handle, &mut visual),
        Some(renamed.clone())
    );
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.find.state.is_none()
    }));
    let remembered = || kingfisher_app::explore_position::load_database(harness.choices.as_ref()).0;
    assert_eq!(remembered(), Some(renamed.clone()));
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_manage_databases_event(ManageDatabasesEvent::AskRemove(renamed), cx);
        ws.on_manage_databases_event(ManageDatabasesEvent::ConfirmRemove, cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(explorer_database(&handle, &mut visual), None);
    assert_eq!(remembered(), None);
}

#[gpui::test]
async fn late_hits_of_the_previous_database_are_dropped(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let other = database.with_file_name("other.duckdb");
    harness.databases.add_database(
        other.clone(),
        default_info("Other", 1),
        vec![game_row(1, "Judit", "Garry")],
    );
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    // The first search has found its games, but the window has not seen them.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.open_find_games_database(database.clone(), cx);
        harness.jobs.run_next();
        ws.open_find_games_database(other, cx);
    });
    visual.run_until_parked();
    assert!(loaded_players(&handle, &mut visual).is_empty());
    settle(&mut visual, &harness);
    assert_eq!(loaded_players(&handle, &mut visual), ["Judit"]);
}

#[gpui::test]
async fn a_game_is_deleted_only_after_a_question_and_the_next_one_is_selected(
    cx: &mut TestAppContext,
) {
    let (harness, _) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    // Nothing is selected yet.
    click_debug(&mut visual, "find-delete");
    assert!(visual.debug_bounds("dialog-choice-delete_game").is_none());
    click_debug(&mut visual, "find-game-row-0");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "find-delete");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("Delete Magnus – Hikaru?"));
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    assert_eq!(loaded_players(&handle, &mut visual), ["Magnus", "Fabiano"]);

    let delete = |visual: &mut VisualTestContext, key: &str| {
        visual.simulate_keystrokes(key);
        settle(visual, &harness);
        draw(visual);
        click_debug(visual, "dialog-choice-delete_game");
        settle(visual, &harness);
        draw(visual);
    };
    delete(&mut visual, "delete");
    assert_eq!(loaded_players(&handle, &mut visual), ["Fabiano"]);
    // The neighbour is selected and the list still has the keyboard.
    harness.databases.fail_change(CleanDatabaseError::InUse);
    delete(&mut visual, "backspace");
    assert!(a11y(&mut visual).contains("The database is open in"));
    assert_eq!(loaded_players(&handle, &mut visual), ["Fabiano"]);
    delete(&mut visual, "backspace");
    assert!(loaded_players(&handle, &mut visual).is_empty());
}

#[gpui::test]
async fn cleaning_up_asks_first_and_reports_what_it_did(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (_, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    let clean = |visual: &mut VisualTestContext, choice: &str| {
        click_debug(visual, "manage-clean");
        settle(visual, &harness);
        draw(visual);
        click_debug(visual, choice);
        settle(visual, &harness);
        draw(visual);
    };
    clean(&mut visual, "dialog-choice-cancel");
    assert!(harness.databases.cleaned().is_empty());
    clean(&mut visual, "dialog-choice-clean");
    assert_eq!(harness.databases.cleaned(), [database]);
    let shown = a11y(&mut visual);
    assert!(shown.contains("1 empty game deleted. The file shrank from 8.0 KiB to 4.0 KiB."));
    click_debug(&mut visual, "clean-dismiss");
    draw(&mut visual);
    assert!(visual.debug_bounds("clean-done").is_none());
    harness.databases.fail_change(CleanDatabaseError::DiskFull);
    clean(&mut visual, "dialog-choice-clean");
    assert!(visual.debug_bounds("clean-error").is_some());
}

#[gpui::test]
async fn a_running_cleaning_can_be_stopped_and_holds_back_other_work(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    let start = |visual: &mut VisualTestContext| {
        workspace_click(&handle, visual, |ws, cx| {
            ws.handle_clean_choice(&database, "clean", cx);
        });
        draw(visual);
    };
    start(&mut visual);
    assert!(visual.debug_bounds("clean-running").is_some());
    click_debug(&mut visual, "manage-remove");
    assert!(visual.debug_bounds("manage-remove-confirm").is_none());
    click_debug(&mut visual, "clean-cancel");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("clean-running").is_none());
    assert!(harness.databases.cleaned().is_empty());

    start(&mut visual);
    assert!(!visual.simulate_close());
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-quit_database");
    settle(&mut visual, &harness);
    assert!(harness.databases.cleaned().is_empty());
    assert!(handle.root(cx).is_err(), "the window is closed");
}

#[gpui::test]
async fn title_and_description_are_edited_with_the_keyboard(cx: &mut TestAppContext) {
    let (harness, _) = seeded_harness();
    let (_, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    select_first_database(&mut visual, &harness);
    click_debug(&mut visual, "manage-rename");
    settle(&mut visual, &harness);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("Club");
    visual.simulate_keystrokes("tab tab");
    visual.simulate_input("Team games");
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("manage-rename-form").is_none());
    let shown = a11y(&mut visual);
    assert!(
        shown.contains("Club") && !shown.contains("Magnus"),
        "{shown}"
    );
    let renamed = harness.databases.renamed();
    let rename = renamed.last().expect("renamed");
    assert_eq!(rename.from, rename.to);
    let labels = (rename.title.as_str(), rename.description.as_str());
    assert_eq!(labels, ("Club", "Team games"));
    // The list has the keyboard again.
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-games-view").is_some());
}

/// Shows the games of the seeded database that name `player`.
async fn open_search(cx: &mut TestAppContext, player: &str) -> (Harness, VisualTestContext) {
    let (harness, _database) = seeded_harness();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for id in ["sidebar-databases", "manage-row-0", "manage-open"] {
        click_debug(&mut visual, id);
        settle(&mut visual, &harness);
        draw(&mut visual);
    }
    if !player.is_empty() {
        click_debug(&mut visual, "find-field-player");
        visual.simulate_input(player);
        visual.simulate_keystrokes("enter");
        settle(&mut visual, &harness);
        draw(&mut visual);
    }
    (harness, visual)
}

#[gpui::test]
async fn the_found_games_are_exported(cx: &mut TestAppContext) {
    let (harness, mut visual) = open_search(cx, "Magnus").await;
    let target = harness.dir.join("magnus.pgn");
    harness.prompts.push_new_path(Ok(Some(target.clone())));
    click_debug(&mut visual, "find-export");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(
        harness
            .prompts
            .new_path_calls()
            .last()
            .and_then(|call| call.1.clone()),
        Some("games.pgn".to_owned())
    );
    let exported = kingfisher_app::export_games::GameId(7);
    assert_eq!(harness.databases.exported(), [Some(vec![exported])]);
    assert!(harness.databases.export_files().contains_key(&target));
    assert!(visual.debug_bounds("manage-export-done").is_some());
}

#[gpui::test]
async fn the_found_games_are_deleted_after_a_question_that_counts_them(cx: &mut TestAppContext) {
    let (harness, mut visual) = open_search(cx, "Magnus").await;
    click_debug(&mut visual, "find-delete-found");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(tree.contains("Delete 1 found game?"), "{tree}");
    assert!(tree.contains("from “games” for good"), "{tree}");
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-game-row-0").is_some());
    click_debug(&mut visual, "find-delete-found");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-delete_game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-game-row-0").is_none());
}

#[gpui::test]
async fn all_games_of_a_database_are_not_deleted_from_its_list(cx: &mut TestAppContext) {
    let (harness, mut visual) = open_search(cx, "").await;
    assert!(visual.debug_bounds("find-export").is_some());
    assert!(visual.debug_bounds("find-delete-found").is_none());
    // The question counts what the fields say, even before the list has followed.
    click_debug(&mut visual, "find-field-player");
    visual.simulate_input("Magnus");
    draw(&mut visual);
    click_debug(&mut visual, "find-delete-found");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("Delete 1 found game?"));
}

#[gpui::test]
async fn the_found_games_are_copied_into_another_database(cx: &mut TestAppContext) {
    let (harness, mut visual) = open_search(cx, "Magnus").await;
    click_debug(&mut visual, "find-copy");
    settle(&mut visual, &harness);
    draw(&mut visual);
    // The database the games are in is no choice.
    assert!(a11y(&mut visual).contains("There is no other database yet"));
    click_debug(&mut visual, "insert-cancel");
    settle(&mut visual, &harness);

    let other = harness.dir.join("databases/zonal.duckdb");
    let info = super::store_databases::default_info("Zonal", 2);
    harness
        .databases
        .add_database(other.clone(), info, Vec::new());
    for id in ["find-back", "manage-refresh", "manage-row-0", "manage-open"] {
        click_debug(&mut visual, id);
        settle(&mut visual, &harness);
        draw(&mut visual);
    }
    // The search is still there.
    click_debug(&mut visual, "find-copy");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(tree.contains("Copy found games"), "{tree}");
    click_debug(&mut visual, "insert-choice-0");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let found = kingfisher_app::export_games::GameId(7);
    assert_eq!(harness.databases.exported(), [Some(vec![found])]);
    let file = harness.dir.join("databases/zonal.copying.pgn");
    assert_eq!(harness.databases.import_calls(), [(other, vec![file])]);
    // The file in between is gone, and the result is shown below the games.
    assert!(harness.databases.export_files().is_empty());
    assert!(visual.debug_bounds("manage-import-summary").is_some());
}
