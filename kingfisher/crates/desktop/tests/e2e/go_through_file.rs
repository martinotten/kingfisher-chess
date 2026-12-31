//! A person goes through the games of a file, completes their facts and names the tab.

use std::path::Path;

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::Program;

const GAMES: &str = "[White \"Anna\"]\n[Black \"Ben\"]\n[Result \"*\"]\n\n1. e4 e5 *\n\n\
    [White \"Cleo\"]\n[Black \"Dora\"]\n[Result \"*\"]\n\n1. d4 d5 *\n";

fn read(file: &Path) -> String {
    std::fs::read_to_string(file).expect("the game file is readable")
}

#[gpui::test]
async fn the_facts_of_two_games_are_completed_one_after_the_other(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let file = folder.path().join("club.pgn");
    std::fs::write(&file, GAMES).expect("game file");

    let mut program = Program::start(cx, profile.path(), std::slice::from_ref(&file)).await;
    program.wait_for("game-chooser");
    program.press("enter");
    program.wait_for("edit-game-view");
    program.press("i");
    program.wait_for("edit-result-draw");
    program.click("edit-result-draw");
    program.press_save();
    program.wait_until("the result in the file", |_| {
        read(&file).contains("1. e4 e5 1/2-1/2")
    });

    // The next game takes the place of the saved one and keeps the panel open.
    program.press("pagedown");
    program.wait_until("the second game", |program| {
        program.accessibility().contains("Cleo")
    });
    program.wait_for("edit-result-white");
    program.click("edit-result-white");
    program.press_save();
    program.wait_until("the second result", |_| {
        read(&file).contains("1. d4 d5 1-0")
    });
    assert!(read(&file).contains("1. e4 e5 1/2-1/2"));

    program.press("f2");
    program.wait_for("rename-tab-apply");
    program.type_text("Club championship");
    program.press("enter");
    program.wait_until("the name on the tab", |program| {
        program.accessibility().contains("Club championship")
    });
    program.ask_to_quit();
    program.wait_for_end();

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_until("the named tab after a restart", |program| {
        program.accessibility().contains("Club championship")
    });
    program.wait_until("the second game after a restart", |program| {
        program.accessibility().contains("Cleo")
    });
    program.ask_to_quit();
    program.wait_for_end();
}
