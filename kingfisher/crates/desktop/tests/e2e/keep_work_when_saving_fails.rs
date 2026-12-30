//! The folder of the open game disappears, for example an unplugged drive.

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::Program;

#[gpui::test]
async fn a_game_that_cannot_be_saved_is_reported_and_survives_a_cancelled_quit(
    cx: &mut TestAppContext,
) {
    let profile = tempdir().expect("profile");
    let drive = tempdir().expect("drive");
    let folder = drive.path().join("stick");
    let file = folder.join("game.pgn");
    let game = "[White \"Anna\"]\n\n1. e4 e5 *\n";
    std::fs::create_dir(&folder).expect("folder");
    std::fs::write(&file, game).expect("game file");

    let mut program = Program::start(cx, profile.path(), std::slice::from_ref(&file)).await;
    program.wait_for("edit-game-view");
    std::fs::remove_dir_all(&folder).expect("the drive is unplugged");
    program.press("right 1");
    program.press_save();
    program.wait_for("decision-dialog");
    program.click("dialog-choice-cancel");
    program.ask_to_quit();
    program.click("dialog-choice-cancel");
    program.wait_until("the closed dialog", |program| {
        !program.shows("decision-dialog")
    });
    assert!(program.shows("edit-game-view"), "the game is still open");

    std::fs::create_dir(&folder).expect("the drive is back");
    std::fs::write(&file, game).expect("with the old file");
    program.press_save();
    program.wait_until("the mark in the file", |_| {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains("e4 $3"))
    });
    program.ask_to_quit();
    program.wait_for_end();
}
