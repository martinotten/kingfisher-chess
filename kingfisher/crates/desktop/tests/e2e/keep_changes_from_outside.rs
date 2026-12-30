//! Another program changes the file while the game is open here.

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::Program;

const OURS: &str = "[White \"Anna\"]\n\n1. e4 e5 *\n";
const THEIRS: &str = "[White \"Clara\"]\n\n1. d4 d5 *\n";

#[gpui::test]
async fn saving_asks_before_it_replaces_what_another_program_wrote(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let file = folder.path().join("shared.pgn");
    std::fs::write(&file, OURS).expect("game file");
    let read = || std::fs::read_to_string(&file).expect("the game file is readable");

    let mut program = Program::start(cx, profile.path(), std::slice::from_ref(&file)).await;
    program.wait_for("edit-game-view");
    std::fs::write(&file, THEIRS).expect("the other program writes");
    program.press("right 1");
    program.press_save();
    program.wait_for("decision-dialog");
    assert_eq!(read(), THEIRS, "nothing is written before the answer");

    program.click("dialog-choice-cancel");
    program.wait_until("the closed dialog", |program| {
        !program.shows("decision-dialog")
    });
    assert_eq!(read(), THEIRS, "cancelling leaves the file alone");

    program.press_save();
    program.click("dialog-choice-overwrite");
    program.wait_until("our game in the file", |_| read().contains("e4 $3"));
    program.ask_to_quit();
    program.wait_for_end();
    assert!(read().contains("Anna"));
}
