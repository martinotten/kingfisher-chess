//! A person opens a game, looks at the engine, marks a move, saves and comes back later.

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::{Program, install_engine};

const GAME: &str =
    "[White \"Anna\"]\n[Black \"Ben\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";

#[gpui::test]
async fn a_saved_game_is_open_at_the_same_move_after_a_restart(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let file = folder.path().join("club.pgn");
    std::fs::write(&file, GAME).expect("game file");
    let engine = install_engine(profile.path());

    let mut program = Program::start(cx, profile.path(), std::slice::from_ref(&file)).await;
    program.wait_for("edit-game-view");
    program.click(&format!("analysis-switch-{engine}"));
    program.wait_for(&format!("analysis-line-{engine}-0"));
    program.press("right 1");
    program.press_save();
    program.wait_until("the first mark in the file", |_| {
        read(&file).contains("e4 $3")
    });
    program.ask_to_quit();
    program.wait_for_end();

    // The second start names no file: the tab and the selected move come from the session.
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("edit-game-view");
    program.press("right 4");
    program.press_save();
    program.wait_until("the second mark in the file", |_| {
        read(&file).contains("e5 $6")
    });
    program.ask_to_quit();
    program.wait_for_end();

    let text = read(&file);
    assert!(
        text.contains("e4 $3"),
        "the first mark is still there: {text}"
    );
    assert!(
        text.contains("Nf3 Nc6 1-0"),
        "the rest is unchanged: {text}"
    );
}

fn read(file: &std::path::Path) -> String {
    std::fs::read_to_string(file).expect("the game file is readable")
}
