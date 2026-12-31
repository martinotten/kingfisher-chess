//! Reviewing a game with a real engine process, from the start to the saved file.

#![allow(
    clippy::disallowed_types,
    reason = "the journeys check that no engine process is left behind"
)]

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::Program;
use crate::play_games::{installed_journey_engine, process_alive};

/// Black gives the queen away with the second move.
const LOST_QUEEN: &str = "[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n\
     1. e4 e5 2. Nf3 Qg5 3. Nxg5 h6 1-0\n";

fn game_file(directory: &Path) -> PathBuf {
    let path = directory.join("queen.pgn");
    std::fs::write(&path, LOST_QUEEN).expect("game file");
    path
}

fn saved(path: &Path) -> String {
    std::fs::read_to_string(path).expect("game file")
}

#[gpui::test]
async fn a_person_reviews_a_game_looks_at_the_mistake_and_keeps_the_report_in_the_file(
    cx: &mut TestAppContext,
) {
    let profile = tempdir().expect("profile");
    let games = tempdir().expect("games");
    let (_, pid_file) = installed_journey_engine(profile.path(), games.path());
    let path = game_file(games.path());
    let mut program = Program::start(cx, profile.path(), std::slice::from_ref(&path)).await;
    program.wait_for("edit-game-view");
    program.press("r");
    program.wait_for("review-form");
    program.click("review-limit-depth");
    program.press("f12");
    program.wait_for("review-result");
    assert!(
        !process_alive(&pid_file),
        "the engine stops with the review"
    );

    // The blunder is the only row; its key shows the move on the board.
    let tree = program.accessibility();
    assert!(tree.contains("2... Qg5"), "{tree}");
    program.click("review-button-ApplyEdits");
    program.wait_for("review-result-applied");
    program.wait_until("the report in the file", |_| {
        saved(&path).contains("[%eval")
    });
    let report = saved(&path);
    assert!(report.contains("Qg5 $4"), "{report}");

    // Undoing the report frees the game for it again; another change does not.
    program.press("ctrl-z");
    program.wait_until("the file without the report", |_| {
        !saved(&path).contains("[%eval")
    });
    assert!(!program.shows("review-result-applied"));
    program.press("end");
    program.press("1");
    program.wait_for("review-result-outdated");
    program.wait_until("the new mark in the file", |_| saved(&path).contains("$3"));
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn a_review_goes_on_behind_another_tab_can_pause_and_ends_with_its_tab(
    cx: &mut TestAppContext,
) {
    let profile = tempdir().expect("profile");
    let games = tempdir().expect("games");
    let (_, pid_file) = installed_journey_engine(profile.path(), games.path());
    let path = game_file(games.path());
    let mut program = Program::start(cx, profile.path(), &[path]).await;
    program.wait_for("edit-game-view");
    program.press("f12");
    program.wait_for("review-partial-moves");
    program.click("review-button-Cancel");
    program.wait_for("review-stopped");
    program.wait_until("the stopped engine", |_| !process_alive(&pid_file));
    program.click("review-button-Resume");
    program.wait_for("review-running");

    program.press("ctrl-n");
    program.wait_for("edit-notation-panel");
    program.wait_until("the end of the hidden review", |_| {
        !process_alive(&pid_file)
    });
    program.press("ctrl-shift-tab");
    program.wait_for("review-result");

    program.click("review-button-NewReport");
    program.click("review-button-Start");
    program.wait_until("the engine of the new review", |_| process_alive(&pid_file));
    program.press("ctrl-w");
    program.wait_until("the engine stopped with its tab", |_| {
        !process_alive(&pid_file)
    });
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn quitting_during_a_review_leaves_no_engine_behind(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let games = tempdir().expect("games");
    let (_, pid_file) = installed_journey_engine(profile.path(), games.path());
    let path = game_file(games.path());
    let mut program = Program::start(cx, profile.path(), &[path]).await;
    program.wait_for("edit-game-view");
    program.press("f12");
    program.wait_for("review-partial-moves");
    assert!(process_alive(&pid_file));
    program.ask_to_quit();
    program.wait_for_end();
    assert!(!process_alive(&pid_file));
}
