//! Setting up an endgame, playing from it, saving it and finding it again.

use std::path::Path;

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::Program;

const ROOK_ENDGAME: &str = "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1";

fn save_image(program: &mut Program<'_>, image: &Path) {
    program.press(if cfg!(target_os = "macos") {
        "cmd-shift-i"
    } else {
        "ctrl-shift-i"
    });
    program.choose_new_file(image.to_path_buf());
    program.wait_until("the image of the board", |_| {
        std::fs::read(image).is_ok_and(|bytes| bytes.starts_with(b"\x89PNG"))
    });
}

#[gpui::test]
async fn a_person_sets_up_an_endgame_plays_saves_and_reopens_it(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let file = folder.path().join("endgame.pgn");

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.click("start-set-up-position");
    program.wait_for("setup-position");
    program.click("setup-clear");
    program.wait_until("the missing kings are named", |program| {
        program.accessibility().contains("king")
    });
    program.click("setup-fen-wrap");
    program.press(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    program.type_text(ROOK_ENDGAME);
    program.click("setup-apply");
    program.wait_for("edit-game-view");
    program.click_board_square("a1");
    program.click_board_square("a8");
    program.wait_until("the check in the move list", |program| {
        program.accessibility().contains("Ra8+")
    });
    save_image(&mut program, &folder.path().join("endgame.png"));
    program.press_save();
    program.choose_new_file(file.clone());
    program.wait_until("the saved game", |_| {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains("1. Ra8+"))
    });
    let saved = std::fs::read_to_string(&file).expect("saved game");
    assert!(
        saved.contains(&format!("[FEN \"{ROOK_ENDGAME}\"]")),
        "{saved}"
    );
    assert!(saved.contains("[SetUp \"1\"]"), "{saved}");
    program.ask_to_quit();
    program.wait_for_end();

    let mut program = Program::start(cx, profile.path(), &[file]).await;
    program.wait_until("the endgame again", |program| {
        program.accessibility().contains("Ra8+")
    });
    program.ask_to_quit();
    program.wait_for_end();
}
