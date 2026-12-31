//! Playing, resigning, analysing and quitting through the real window and UCI engine.

#![allow(
    clippy::disallowed_types,
    reason = "the journey checks that the real UCI engine process has exited after quitting"
)]

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::{Program, install_engine_at};
use crate::play_uci_engine::{ENGINE_NAME, engine_binary};

fn engine_script(directory: &Path) -> (PathBuf, PathBuf) {
    let pid_file = directory.join("journey-engine.pid");
    let script = directory.join("journey-engine.sh");
    let binary = engine_binary();
    let arguments = binary.arguments.join(" ");
    let body = format!(
        "#!/bin/sh\necho $$ > '{}'\nexec '{}' {}\n",
        pid_file.display(),
        binary.path.display(),
        arguments
    );
    std::fs::write(&script, body).expect("engine script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&script).expect("meta").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).expect("chmod");
    }
    (script, pid_file)
}

pub(crate) fn installed_journey_engine(profile: &Path, directory: &Path) -> (String, PathBuf) {
    let (script, pid_file) = engine_script(directory);
    let id = install_engine_at(profile, script, ENGINE_NAME);
    (id, pid_file)
}

fn wait_for_engine_reply(program: &mut Program<'_>) {
    program.wait_until("the engine reply", |program| {
        program.accessibility().contains("e4 a6")
    });
}

fn wait_for_both_moves_in_the_session(program: &mut Program<'_>, profile: &Path) {
    program.wait_until("both moves in the session", |_| {
        std::fs::read_to_string(profile.join("tabs.json"))
            .map(|text| text.contains("1. e4 {[%clk") && text.contains("]} 1... a6 {[%clk"))
            .unwrap_or(false)
    });
}

#[gpui::test]
async fn a_person_plays_resigns_analyses_and_returns_to_the_play_setup_after_restart(
    cx: &mut TestAppContext,
) {
    let profile = tempdir().expect("profile");
    let scripts = tempdir().expect("scripts");
    let (_id, pid_file) = installed_journey_engine(profile.path(), scripts.path());
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-play-engine");
    program.click("start-play-engine");
    program.wait_for("play-setup");
    assert!(!program.shows("play-engines-empty"));
    program.click("play-start-game");
    program.wait_for("play-game");
    program.click_board_square("e2");
    program.click_board_square("e4");
    program.wait_for("play-move-0");
    wait_for_engine_reply(&mut program);
    program.click("play-resign");
    program.wait_for("play-resign-confirm");
    program.click("play-resign-confirm");
    program.wait_for("play-result");
    program.click("play-analyse");
    program.wait_for("edit-game-view");
    let tree = program.accessibility();
    assert!(tree.contains("e4"), "{tree}");
    program.press("ctrl-w");
    program.wait_for("dialog-choice-discard");
    program.click("dialog-choice-discard");
    program.wait_for("play-setup");
    program.ask_to_quit();
    program.wait_for_end();
    assert!(!process_alive(pid_file.as_path()));
    let session = std::fs::read_to_string(profile.path().join("tabs.json")).expect("session");
    assert!(session.contains("\"play_engine\""), "{session}");
    assert!(session.contains("\"pgn\": null"), "{session}");

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("play-setup");
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn a_move_entered_while_the_engine_thinks_follows_its_reply(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let scripts = tempdir().expect("scripts");
    installed_journey_engine(profile.path(), scripts.path());
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.click("start-play-engine");
    program.click("play-second-strength-time-per-move");
    program.click("play-second-strength-wrap");
    program.press("ctrl-a");
    // Seconds: long enough to enter a move, short enough to wait for.
    program.type_text("2");
    program.click("play-start-game");
    program.wait_for("play-game");
    program.click_board_square("e2");
    program.click_board_square("e4");
    program.wait_for("play-move-0");
    program.click_board_square("g1");
    program.click_board_square("f3");
    program.wait_for("play-premove");
    assert!(!program.accessibility().contains("e4 a6"));
    program.wait_until("the engine reply and the move after it", |program| {
        program.accessibility().contains("Nf3")
    });
    assert!(program.accessibility().contains("e4 a6"));
    assert!(!program.shows("play-premove"));
    program.crash();
}

#[gpui::test]
async fn a_quitting_running_game_ends_its_uci_engine_process(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let scripts = tempdir().expect("scripts");
    let (_id, pid_file) = installed_journey_engine(profile.path(), scripts.path());
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-play-engine");
    program.click("start-play-engine");
    program.wait_for("play-setup");
    program.click("play-start-game");
    program.wait_for("play-game");
    program.click_board_square("e2");
    program.click_board_square("e4");
    program.wait_for("play-move-0");
    wait_for_engine_reply(&mut program);
    program.wait_until("the engine process pid", |_| {
        std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .is_some()
    });
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("pid")
        .trim()
        .parse()
        .expect("pid number");
    assert!(process_alive_path(pid), "engine starts while playing");
    program.ask_to_quit();
    program.wait_for("dialog-choice-end_game");
    program.click("dialog-choice-end_game");
    program.wait_for("dialog-choice-discard_all");
    program.click_ending("dialog-choice-discard_all");
    program.wait_for_end();
    assert!(
        !process_alive_path(pid),
        "engine process {pid} stops before quit"
    );
}

#[gpui::test]
async fn a_crash_restores_played_moves_as_an_ordinary_unsaved_game_tab(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let scripts = tempdir().expect("scripts");
    let (_id, _pid_file) = installed_journey_engine(profile.path(), scripts.path());
    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("start-play-engine");
    program.click("start-play-engine");
    program.wait_for("play-setup");
    program.click("play-start-game");
    program.wait_for("play-game");
    program.click_board_square("e2");
    program.click_board_square("e4");
    program.wait_for("play-move-0");
    wait_for_engine_reply(&mut program);
    wait_for_both_moves_in_the_session(&mut program, profile.path());
    program.crash();

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("edit-game-view");
    let tree = program.accessibility();
    assert!(tree.contains("e4"), "{tree}");
    assert!(tree.contains("a6"), "{tree}");
    program.press("ctrl-w");
    program.wait_for("dialog-choice-discard");
    program.click("dialog-choice-discard");
    program.ask_to_quit();
    program.wait_for_end();
}

pub(crate) fn process_alive(pid_file: &Path) -> bool {
    let pid = std::fs::read_to_string(pid_file)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok());
    pid.is_some_and(process_alive_path)
}

fn process_alive_path(pid: u32) -> bool {
    if Path::new("/proc").is_dir() {
        return Path::new(&format!("/proc/{pid}")).exists();
    }
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
