//! Changing settings, playing on with them and finding them after a restart.

use std::sync::Arc;

use futures_util::future::{BoxFuture, ready};
use gpui::TestAppContext;
use kingfisher_app::check_update::{UpdateError, UpdateHttp, UpdateRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_desktop::connect_servers::Servers;
use tempfile::tempdir;

use crate::drive_program::Program;

const RELEASE: &str =
    "https://github.com/martinotten/kingfisher-chess/releases/tag/kingfisher-chess-v99.0.0";

#[gpui::test]
async fn a_person_changes_settings_and_finds_them_after_a_restart(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.click("sidebar-settings");
    program.wait_for("settings-page");
    program.click("settings-language-de");
    program.wait_until("the German page", |program| {
        program
            .accessibility()
            .contains("Einstellungen durchsuchen")
    });
    program.click("settings-section-board");
    program.wait_for("settings-row-coordinates");
    program.click("settings-coordinates-outside");
    program.click("settings-section-files");
    program.wait_for("settings-row-auto-save");
    program.click("settings-auto-save");
    program.click("sidebar-board");
    program.click("start-new-game");
    program.wait_for("edit-game-view");
    program.click_board_square("e2");
    program.click_board_square("e4");
    program.wait_until("the move", |program| program.accessibility().contains("e4"));
    program.press_save();
    program.choose_new_file(profile.path().join("game.pgn"));
    program.wait_until("the saved game", |_| {
        std::fs::read_to_string(profile.path().join("game.pgn"))
            .is_ok_and(|text| text.contains("1. e4"))
    });
    program.ask_to_quit();
    program.wait_for_end();

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("edit-game-view");
    program.click("sidebar-settings");
    program.wait_until("the German page again", |program| {
        program
            .accessibility()
            .contains("Einstellungen durchsuchen")
    });
    program.ask_to_quit();
    program.wait_for_end();
}

/// GitHub with one published release.
struct GitHub;

impl UpdateHttp for GitHub {
    fn fetch(
        &self,
        _: UpdateRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, UpdateError>> {
        let releases =
            format!(r#"[{{"tag_name": "kingfisher-chess-v99.0.0", "html_url": "{RELEASE}"}}]"#);
        Box::pin(ready(Ok(releases.into_bytes())))
    }
}

#[gpui::test]
async fn a_person_finds_a_newer_version(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let servers = || Servers {
        releases: Arc::new(GitHub),
        ..Servers::unreachable()
    };
    let mut program = Program::start_with(cx, profile.path(), &[], |_, _| servers()).await;
    program.click("sidebar-settings");
    program.click("settings-section-about");
    program.click("settings-version-change");
    program.wait_until("the newer version", |program| {
        program.accessibility().contains("newer: 99.0.0")
    });
    program.click("settings-version-change");
    assert_eq!(program.opened_url().as_deref(), Some(RELEASE));
    program.ask_to_quit();
    program.wait_for_end();
}
