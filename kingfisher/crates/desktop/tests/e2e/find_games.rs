//! Building a database from a file, searching it and studying its games.

use std::path::Path;

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::Program;

const GAMES: &str = r#"[Event "Club"]
[White "Judit"]
[Black "Garry"]
[Date "2024.01.02"]
[Result "1-0"]

1. e4 e5 2. Nf3 1-0

[Event "Club"]
[White "Vera"]
[Black "Judit"]
[Date "2024.02.03"]
[Result "0-1"]

1. d4 d5 0-1

[Event "Open"]
[White "Vera"]
[Black "Garry"]
[Date "2024.03.04"]
[Result "1/2-1/2"]

1. e4 c5 1/2-1/2
"#;

fn wait_for_text(program: &mut Program<'_>, text: &str) {
    program.wait_until(text, |program| program.accessibility().contains(text));
}

/// Creates a database on the databases page and fills it from a file.
fn build_club_database(program: &mut Program<'_>, folder: &Path) {
    let source = folder.join("club.pgn");
    std::fs::write(&source, GAMES).expect("source");
    program.press("ctrl-shift-d");
    program.click("manage-new-database");
    program.click("manage-create-title-field");
    program.type_text("Club games");
    program.press("enter");
    program.click("manage-row-0");
    program.click("manage-import");
    program.choose_files(vec![source]);
    program.wait_for("manage-import-summary");
}

#[gpui::test]
async fn a_person_imports_searches_studies_and_exports_games(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let files = tempdir().expect("files");
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-page");

    build_club_database(&mut program, files.path());

    program.click("manage-open");
    program.wait_for("find-game-row-2");
    program.click("find-field-player");
    program.type_text("Judit");
    program.wait_until("only the games of one player", |program| {
        program.shows("find-game-row-1") && !program.shows("find-game-row-2")
    });
    program.click("find-tab-players");
    program.click("find-player-row-0");
    program.wait_for("player-results");
    let tree = program.accessibility();
    assert!(tree.contains("Sicilian Defense: 1, 50%"), "{tree}");
    program.click("find-tab-games");
    program.double_click("find-game-row-0");
    program.wait_for("edit-game-view");
    program.press("home b");
    program.wait_for("explore-move-1");
    let tree = program.accessibility();
    assert!(tree.contains("e4") && tree.contains("d4"), "{tree}");

    program.press("ctrl-shift-d");
    program.click("find-back");
    program.click("manage-export");
    let target = files.path().join("export.pgn");
    program.choose_new_file(target.clone());
    program.wait_for("manage-export-done");
    let exported = std::fs::read_to_string(&target).expect("export");
    assert_eq!(exported.matches("[Event ").count(), 3, "{exported}");
    assert!(exported.contains("1. e4 c5"), "{exported}");
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn databases_and_the_explorer_are_there_after_a_restart(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let files = tempdir().expect("files");
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-page");
    build_club_database(&mut program, files.path());
    program.click("manage-open");
    program.wait_for("find-game-row-2");
    program.ask_to_quit();
    program.wait_for_end();

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-page");
    program.press("ctrl-shift-d");
    program.wait_for("manage-row-0");
    wait_for_text(&mut program, "Club games");
    program.press("ctrl-n");
    program.wait_for("edit-game-view");
    program.press("b");
    program.wait_for("explore-move-1");
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn a_deleted_game_stays_away_until_it_is_imported_again(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let files = tempdir().expect("files");
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-page");
    build_club_database(&mut program, files.path());
    program.click("manage-open");
    program.wait_for("find-game-row-2");
    program.click("find-game-row-0");
    program.press("delete");
    program.click("dialog-choice-delete_game");
    program.wait_until("two games are left", |program| {
        !program.shows("find-game-row-2")
    });
    program.click("find-back");
    program.click("manage-clean");
    program.click("dialog-choice-clean");
    program.wait_for("clean-done");
    program.click("manage-open");
    program.wait_for("find-game-row-1");
    assert!(!program.shows("find-game-row-2"));

    program.click("find-back");
    program.click("manage-import");
    program.choose_files(vec![files.path().join("club.pgn")]);
    program.wait_for("manage-import-summary");
    program.click("manage-open");
    program.wait_for("find-game-row-2");
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn an_own_game_joins_the_database_and_later_changes_reach_it(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let files = tempdir().expect("files");
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-page");
    build_club_database(&mut program, files.path());
    program.press("ctrl-n");
    for square in ["b2", "b4"] {
        program.click_board_square(square);
    }
    program.press("ctrl-alt-s");
    program.wait_for("insert-choice-0");
    program.press("enter");
    wait_for_text(&mut program, "club-games · game 4");
    for square in ["e7", "e5"] {
        program.click_board_square(square);
    }
    program.press_save();
    program.press("ctrl-shift-d");
    program.click("manage-open");
    program.wait_for("find-game-row-3");
    assert!(!program.shows("find-game-row-4"));
    program.ask_to_quit();
    program.wait_for_end();

    // The game still belongs to the database, which finds both of its moves.
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("edit-game-view");
    program.press("home right b");
    program.wait_until("the answer to 1. b4", |program| {
        let tree = program.accessibility();
        program.shows("explore-move-0") && tree.contains("e5")
    });
    program.click_board_square("a2");
    program.press("ctrl-w");
    assert!(!program.shows("dialog-choice-save"));
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn found_games_move_into_another_database(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let files = tempdir().expect("files");
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-page");
    build_club_database(&mut program, files.path());
    program.click("manage-new-database");
    program.click("manage-create-title-field");
    program.type_text("Judit");
    program.press("enter");
    program.wait_for("manage-row-1");
    program.click("manage-row-0");
    program.click("manage-open");
    program.wait_for("find-game-row-2");
    program.click("find-field-player");
    program.type_text("Judit");
    program.wait_until("only the games of one player", |program| {
        program.shows("find-game-row-1") && !program.shows("find-game-row-2")
    });

    program.click("find-copy");
    program.click("insert-choice-0");
    program.wait_for("manage-import-summary");
    program.click("find-delete-found");
    wait_for_text(&mut program, "Delete 2 found games?");
    program.click("dialog-choice-delete_game");
    program.wait_until("none of these games is left", |program| {
        !program.shows("find-game-row-0")
    });

    // The other database has both of them, and nothing else is left in its folder.
    program.click("find-back");
    program.click("manage-row-1");
    program.click("manage-open");
    program.wait_for("find-game-row-1");
    assert!(!program.shows("find-game-row-2"));
    let folder = profile.path().join("databases");
    let left: Vec<_> = std::fs::read_dir(&folder)
        .expect("databases")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "pgn"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    program.ask_to_quit();
    program.wait_for_end();
}
