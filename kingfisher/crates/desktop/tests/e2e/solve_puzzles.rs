//! Importing a puzzle list, solving and failing puzzles, and returning after a restart.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use gpui::{App, TestAppContext};
use kingfisher_ui::draw_board::Orientation;
use kingfisher_ui::open_window::{NewPathPrompt, PromptError, PromptPaths};
use tempfile::tempdir;

use crate::drive_program::Program;

struct ScriptedPrompts {
    paths: Mutex<VecDeque<Result<Option<Vec<PathBuf>>, String>>>,
    new_paths: Mutex<VecDeque<Result<Option<PathBuf>, String>>>,
}

impl ScriptedPrompts {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            paths: Mutex::new(VecDeque::new()),
            new_paths: Mutex::new(VecDeque::new()),
        })
    }

    fn push_paths(&self, result: Result<Option<Vec<PathBuf>>, String>) {
        lock(&self.paths).push_back(result);
    }

    fn push_new_path(&self, result: Result<Option<PathBuf>, String>) {
        lock(&self.new_paths).push_back(result);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl PromptPaths for ScriptedPrompts {
    fn prompt_for_paths(
        &self,
        _cx: &App,
        _title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<Vec<PathBuf>>, PromptError>> {
        let result = lock(&self.paths)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }

    fn prompt_for_new_path(
        &self,
        _cx: &App,
        _prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        let result = lock(&self.new_paths)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }
}

fn puzzle_csv() -> String {
    let header = "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags";
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let line = |id: &str, rating: u16, theme: &str| {
        format!("{id},{fen},e2e4 e7e5,{rating},50,80,100,{theme},https://example.org,opening")
    };
    format!(
        "{header}\n{}\n{}\n{}\n{}\n",
        line("p1", 1200, "mate"),
        line("p2", 1300, "endgame"),
        line("p3", 1400, "opening"),
        line("p4", 1500, "mate"),
    )
}

fn shown_rating(tree: &str) -> Option<u16> {
    let start = tree.find("Rating: ")? + "Rating: ".len();
    let digits: String = tree[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn wait_for_rating(program: &mut Program<'_>, wanted: impl Fn(u16) -> bool) -> u16 {
    let mut found = None;
    program.wait_until("the puzzle rating", |program| {
        let rating = shown_rating(&program.accessibility());
        if let Some(rating) = rating
            && wanted(rating)
        {
            found = Some(rating);
            true
        } else {
            false
        }
    });
    found.expect("rating was shown")
}

fn wait_for_board_ready(program: &mut Program<'_>) {
    program.wait_for("puzzle-board");
    program.wait_until("the opponent setup move", |program| {
        !program.shows("solve-opponent-moving")
    });
}

#[gpui::test]
async fn a_person_imports_solves_fails_and_continues_after_restart(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let source = folder.path().join("puzzles.csv");
    let target = folder.path().join("training.duckdb");
    std::fs::write(&source, puzzle_csv()).expect("puzzle list");
    let prompts = ScriptedPrompts::new();
    prompts.push_paths(Ok(Some(vec![source.clone()])));
    prompts.push_new_path(Ok(Some(target.clone())));

    let mut program = Program::start_with_prompts(cx, profile.path(), &[], prompts).await;
    program.wait_for("start-puzzles");
    program.click("start-puzzles");
    program.wait_for("solve-no-database");
    program.click("solve-import");
    program.wait_for("import-puzzles-view");
    program.click("import-choose-source");
    program.wait_until("the chosen puzzle list", |program| {
        program.accessibility().contains("puzzles.csv")
    });
    program.click("import-choose-target");
    program.wait_until("the chosen database path", |program| {
        program.accessibility().contains("training.duckdb")
    });
    program.click("import-start");
    program.wait_for("import-solve");
    program.wait_until("the imported database", |_| target.is_file());
    program.click("import-solve");
    wait_for_board_ready(&mut program);
    let first = wait_for_rating(&mut program, |_| true);
    program.click_board_square_oriented("e7", Orientation::BlackBottom);
    program.click_board_square_oriented("e5", Orientation::BlackBottom);
    program.wait_for("solve-result");
    program.wait_until("the solved result", |program| {
        program.accessibility().contains("Solved!")
    });
    program.press("n");
    program.wait_until("the second puzzle", |program| {
        shown_rating(&program.accessibility()).is_some_and(|rating| rating != first)
    });
    wait_for_board_ready(&mut program);
    let second = wait_for_rating(&mut program, |rating| rating != first);
    program.click_board_square_oriented("e7", Orientation::BlackBottom);
    program.click_board_square_oriented("e6", Orientation::BlackBottom);
    program.wait_for("solve-result");
    program.wait_until("the failed result", |program| {
        program.accessibility().contains("Wrong move")
    });
    program.press("n");
    program.wait_until("the third puzzle", |program| {
        shown_rating(&program.accessibility())
            .is_some_and(|rating| rating != first && rating != second)
    });
    wait_for_board_ready(&mut program);
    let third = wait_for_rating(&mut program, |rating| rating != first && rating != second);
    let stats = program.accessibility();
    assert!(stats.contains("Solved: 1, wrong: 1"), "{stats}");
    program.ask_to_quit();
    program.wait_for_end();
    assert!(target.is_file());
    assert!(
        std::fs::read_to_string(profile.path().join("choices.json"))
            .is_ok_and(|text| text.contains("training.duckdb")),
        "last puzzle database is remembered"
    );

    let prompts = ScriptedPrompts::new();
    let mut program = Program::start_with_prompts(cx, profile.path(), &[], prompts).await;
    wait_for_board_ready(&mut program);
    assert_eq!(
        wait_for_rating(&mut program, |rating| rating == third),
        third
    );
    let stats = program.accessibility();
    assert!(stats.contains("Solved: 1, wrong: 1"), "{stats}");
    program.press("n");
    program.wait_until("the fourth puzzle", |program| {
        shown_rating(&program.accessibility())
            .is_some_and(|rating| rating != first && rating != second && rating != third)
    });
    wait_for_board_ready(&mut program);
    let fourth = wait_for_rating(&mut program, |rating| {
        rating != first && rating != second && rating != third
    });
    assert_ne!(fourth, third);
    let stats = program.accessibility();
    assert!(stats.contains("Solved: 1, wrong: 1"), "{stats}");
    program.ask_to_quit();
    program.wait_for_end();
}
