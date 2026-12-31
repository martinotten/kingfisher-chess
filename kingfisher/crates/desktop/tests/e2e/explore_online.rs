//! Looking at master games beside a game, opening one of them, and asking the endgame tablebase.

use std::sync::{Arc, Mutex};

use futures_util::future::{BoxFuture, ready};
use gpui::TestAppContext;
use kingfisher_app::explore_online::{ExplorerError, ExplorerHttp, ExplorerRequest};
use kingfisher_app::probe_tablebase::{TablebaseError, TablebaseHttp, TablebaseRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_desktop::connect_servers::Servers;
use tempfile::tempdir;

use crate::drive_program::Program;

const START: &str = r#"{"white": 5, "draws": 3, "black": 2,
    "moves": [{"uci": "e2e4", "white": 5, "draws": 3, "black": 2, "averageRating": 2700}],
    "topGames": [{"uci": "e2e4", "id": "abcdefgh", "winner": "white", "year": 2025,
        "white": {"name": "Carlsen", "rating": 2839},
        "black": {"name": "Nakamura", "rating": 2816}}],
    "opening": null}"#;
const AFTER_E4: &str = r#"{"white": 1, "draws": 0, "black": 1,
    "moves": [{"uci": "c7c5", "white": 1, "draws": 0, "black": 1}],
    "opening": {"eco": "B00", "name": "King's Pawn"}}"#;
const GAME: &str = "[White \"Carlsen\"]\n[Black \"Nakamura\"]\n\n1. e4 c5 2. Nf3 1-0\n";
const ENDGAME: &str = r#"{"category": "win", "dtm": 13, "moves": [
    {"uci": "h7h8q", "category": "loss", "dtm": -12, "dtz": -2},
    {"uci": "g7f6", "category": "draw", "dtm": null, "dtz": 0}]}"#;

/// Lichess with a few answers; it remembers what it was asked.
#[derive(Default)]
struct Lichess {
    asked: Mutex<Vec<String>>,
}

impl Lichess {
    fn servers(self: &Arc<Self>) -> Servers {
        Servers {
            explorer: Arc::clone(self) as Arc<dyn ExplorerHttp>,
            tablebase: Arc::clone(self) as Arc<dyn TablebaseHttp>,
            ..Servers::unreachable()
        }
    }

    fn answer(&self, url: String, body: &str) -> Vec<u8> {
        self.asked.lock().expect("lock").push(url);
        body.as_bytes().to_vec()
    }
}

impl ExplorerHttp for Lichess {
    fn fetch(
        &self,
        request: ExplorerRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        let url = request.url;
        let body = if url.ends_with("/masters/pgn/abcdefgh") {
            GAME
        } else if url.contains("RNBQKBNR") && url.contains("4P3") {
            AFTER_E4
        } else {
            START
        };
        Box::pin(ready(Ok(self.answer(url, body))))
    }
}

impl TablebaseHttp for Lichess {
    fn fetch(
        &self,
        request: TablebaseRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, TablebaseError>> {
        Box::pin(ready(Ok(self.answer(request.url, ENDGAME))))
    }
}

fn wait_for_text(program: &mut Program<'_>, text: &str) {
    program.wait_until(text, |program| program.accessibility().contains(text));
}

fn quit_without_saving(mut program: Program<'_>) {
    program.ask_to_quit();
    program.wait_for("dialog-choice-discard_all");
    program.click_ending("dialog-choice-discard_all");
    program.wait_for_end();
}

#[gpui::test]
async fn a_person_follows_master_games_and_looks_up_an_endgame(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let lichess = Arc::new(Lichess::default());

    let mut program = Program::start_with(cx, profile.path(), &[], |_, _| lichess.servers()).await;
    program.click("start-new-game");
    program.click("game-panel-tab-explorer");
    program.click("explorer-masters");
    wait_for_text(&mut program, "Carlsen (2839) – Nakamura (2816)");
    program.click("explore-move-0");
    wait_for_text(&mut program, "B00 King's Pawn");
    program.press("left");
    program.wait_for("online-game-0");
    program.click("online-game-0");
    wait_for_text(&mut program, "Carlsen – Nakamura");
    wait_for_text(&mut program, "Nf3");
    quit_without_saving(program);

    // Another day, an endgame from a file: the source is remembered, the tablebase appears.
    let file = folder.path().join("endgame.pgn");
    let pgn = "[SetUp \"1\"]\n[FEN \"4k3/6KP/8/8/8/8/7p/8 w - - 0 1\"]\n\n*\n";
    std::fs::write(&file, pgn).expect("endgame");
    let mut program =
        Program::start_with(cx, profile.path(), &[file], |_, _| lichess.servers()).await;
    // The game of the other day is back first; every game has its own side panel.
    wait_for_text(&mut program, "endgame.pgn");
    program.wait_for("edit-game-view");
    program.click("game-panel-tab-explorer");
    wait_for_text(&mut program, "White wins · mate in 7");
    assert!(program.accessibility().contains("h8=Q+ · wins · mate in 6"));
    program.click("tablebase-move-0");
    program.click("game-panel-tab-moves");
    wait_for_text(&mut program, "h8=Q+");
    quit_without_saving(program);
    let asked = lichess.asked.lock().expect("lock");
    let games = asked.iter().filter(|url| url.contains("/pgn/")).count();
    assert_eq!(games, 1, "{asked:?}");
}
