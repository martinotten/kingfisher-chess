//! Opening a game from a link, going through it and keeping it as a file.

use std::sync::Arc;

use futures_util::future::{BoxFuture, ready};
use gpui::{ClipboardItem, TestAppContext};
use kingfisher_app::paste_game::{LinkHttp, LinkRequest, PasteError};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_desktop::connect_servers::Servers;
use tempfile::tempdir;

use crate::drive_program::Program;

/// Chess.com with one game: 1. e4 c5 2. Nf3.
struct ChessCom;

impl LinkHttp for ChessCom {
    fn fetch(
        &self,
        request: LinkRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, PasteError>> {
        let known = "https://www.chess.com/callback/live/game/42";
        assert_eq!(request.url, known);
        let game = r#"{"game": {"moveList": "mCYIgv", "pgnHeaders":
            {"White": "Anna", "Black": "Ben", "Result": "1-0"}}}"#;
        Box::pin(ready(Ok(game.as_bytes().to_vec())))
    }
}

#[gpui::test]
async fn a_person_keeps_a_game_from_a_link(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let servers = || Servers {
        games: Arc::new(ChessCom),
        ..Servers::unreachable()
    };
    let mut program = Program::start_with(cx, profile.path(), &[], |_, _| servers()).await;
    program.click("start-paste-game");
    program.wait_for("paste-game-text");
    let link = "https://www.chess.com/game/live/42";
    program.copy(ClipboardItem::new_string(link.to_owned()));
    program.press("ctrl-v");
    program.click("paste-game-open");
    program.wait_until("the game", |program| {
        let shown = program.accessibility();
        shown.contains("Anna – Ben") && shown.contains("Nf3")
    });
    // The copied game can be pasted again as it was.
    program.press("ctrl-k");
    program.press("ctrl-shift-v");
    program.wait_for("paste-game-text");
    program.press("ctrl-v");
    program.wait_until("the copied game", |program| {
        program.accessibility().contains("1. e4 c5 2. Nf3 1-0")
    });
    program.press("escape");
    let file = folder.path().join("kept.pgn");
    program.press_save();
    program.choose_new_file(file.clone());
    program.wait_until("the file", |_| file.exists());
    let text = std::fs::read_to_string(&file).expect("saved");
    assert!(
        text.contains("[White \"Anna\"]") && text.contains("1. e4 c5 2. Nf3 1-0"),
        "{text}"
    );
    program.ask_to_quit();
    program.wait_for_end();
}
