//! Importing a puzzle list, solving and failing puzzles, and returning after a restart.

use std::path::Path;
use std::sync::Arc;

use futures_util::future::{BoxFuture, ready};
use gpui::TestAppContext;
use kingfisher_app::import_puzzles::{ImportPuzzlesError, ListJob, PuzzleListPort};
use kingfisher_desktop::connect_servers::Servers;
use kingfisher_ui::draw_board::Orientation;
use tempfile::tempdir;

use crate::drive_program::Program;

fn puzzle_csv() -> String {
    let header =
        "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags";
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

fn import_puzzle_list(program: &mut Program<'_>, source: &Path, target: &Path) {
    program.click("start-puzzles");
    program.wait_for("solve-no-database");
    program.click("solve-import");
    program.wait_for("import-puzzles-view");
    program.click("import-choose-source");
    program.choose_files(vec![source.to_path_buf()]);
    program.wait_until("the chosen puzzle list", |program| {
        program.accessibility().contains("puzzles.csv")
    });
    program.click("import-choose-target");
    program.choose_new_file(target.to_path_buf());
    program.wait_until("the chosen database path", |program| {
        program.accessibility().contains("training.duckdb")
    });
    program.click("import-start");
    program.click("import-solve");
    assert!(target.is_file());
}

/// Plays Black's pawn from e7 to `target` and waits for the verdict.
fn answer(program: &mut Program<'_>, target: &str, verdict: &str) {
    program.click_square_seen_from(Orientation::BlackBottom, "e7");
    program.click_square_seen_from(Orientation::BlackBottom, target);
    program.wait_until(verdict, |program| program.accessibility().contains(verdict));
}

/// Goes on to a puzzle not seen before; ratings tell the puzzles apart.
fn next_puzzle(program: &mut Program<'_>, seen: &mut Vec<u16>) {
    program.press("n");
    let rating = wait_for_rating(program, |rating| !seen.contains(&rating));
    seen.push(rating);
    wait_for_board_ready(program);
}

fn assert_one_solved_and_one_wrong(program: &mut Program<'_>) {
    let tree = program.accessibility();
    assert!(tree.contains("Solved: 1, wrong: 1"), "{tree}");
}

#[gpui::test]
async fn a_person_imports_solves_fails_and_continues_after_restart(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let source = folder.path().join("puzzles.csv");
    let target = folder.path().join("training.duckdb");
    std::fs::write(&source, puzzle_csv()).expect("puzzle list");

    let mut program = Program::start(cx, profile.path(), &[]).await;
    import_puzzle_list(&mut program, &source, &target);
    wait_for_board_ready(&mut program);
    let mut seen = vec![wait_for_rating(&mut program, |_| true)];
    answer(&mut program, "e5", "Solved!");
    next_puzzle(&mut program, &mut seen);
    answer(&mut program, "e6", "Wrong move");
    next_puzzle(&mut program, &mut seen);
    assert_one_solved_and_one_wrong(&mut program);
    program.ask_to_quit();
    program.wait_for_end();

    let mut program = Program::start(cx, profile.path(), &[]).await;
    wait_for_board_ready(&mut program);
    assert_eq!(
        Some(&wait_for_rating(&mut program, |_| true)),
        seen.last(),
        "the open puzzle comes back"
    );
    assert_one_solved_and_one_wrong(&mut program);
    next_puzzle(&mut program, &mut seen);
    assert_eq!(seen.len(), 4);
    program.ask_to_quit();
    program.wait_for_end();
}

/// Lichess with a short puzzle list.
struct ShortList;

impl PuzzleListPort for ShortList {
    fn download(&self, job: ListJob) -> BoxFuture<'static, Result<(), ImportPuzzlesError>> {
        let packed = zstd::encode_all(puzzle_csv().as_bytes(), 1).expect("packed list");
        std::fs::write(&job.target, packed).expect("list on disk");
        Box::pin(ready(Ok(())))
    }

    fn discard(&self, list: &Path) {
        std::fs::remove_file(list).expect("the list was there");
    }
}

#[gpui::test]
async fn a_person_without_puzzles_gets_those_of_lichess(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let servers = || Servers {
        puzzles: Arc::new(ShortList),
        ..Servers::unreachable()
    };
    let mut program = Program::start_with(cx, profile.path(), &[], |_, _| servers()).await;
    program.click("start-puzzles");
    program.click("solve-import");
    program.click("import-download");
    let target = folder.path().join("lichess-puzzles.duckdb");
    program.choose_new_file(target.clone());
    program.click("import-solve");
    wait_for_board_ready(&mut program);
    answer(&mut program, "e5", "Solved!");
    let files: Vec<_> = std::fs::read_dir(folder.path())
        .expect("folder")
        .map(|entry| entry.expect("file").path())
        .collect();
    assert_eq!(files, [target], "the downloaded list is gone");
    program.ask_to_quit();
    program.wait_for_end();
}
