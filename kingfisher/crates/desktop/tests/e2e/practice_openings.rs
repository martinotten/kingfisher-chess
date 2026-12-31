//! Practising a repertoire, closing a gap in its file and going on after a restart.

use gpui::TestAppContext;
use tempfile::tempdir;

use crate::drive_program::Program;

fn wait_for_text(program: &mut Program<'_>, text: &str) {
    program.wait_until(text, |program| program.accessibility().contains(text));
}

/// Plays one move for White and waits for the verdict.
fn answer(program: &mut Program<'_>, squares: [&str; 2], verdict: &str) {
    for square in squares {
        program.click_board_square(square);
    }
    wait_for_text(program, verdict);
}

#[gpui::test]
async fn a_person_practises_closes_a_gap_and_goes_on_after_a_restart(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let file = folder.path().join("italian.pgn");
    let pgn = "[Event \"Italian\"]\n\n1. e4 e5 (1... c5) 2. Nf3 Nc6 3. Bc4 *\n";
    std::fs::write(&file, pgn).expect("repertoire");

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.click("start-practice");
    program.click("practice-choose-file");
    program.choose_files(vec![file.clone()]);
    program.wait_for("practice-overview");
    wait_for_text(&mut program, "italian · White");
    program.press("p");
    answer(&mut program, ["e2", "e4"], "Correct: e4.");
    // The next card follows by itself.
    wait_for_text(&mut program, "Line: 1. e4 e5");
    answer(&mut program, ["b1", "c3"], "Wrong move: Nc3.");
    program.press("s");
    wait_for_text(&mut program, "Answer: Nf3.");
    program.press("escape");

    // The answer to 1... c5 is missing: it is added in the file itself.
    program.click("practice-gap-0");
    program.wait_for("edit-notation-panel");
    answer(&mut program, ["g1", "f3"], "Nf3");
    program.press_save();
    let saved = || std::fs::read_to_string(&file).expect("repertoire");
    program.wait_until("the saved answer", |_| saved().contains("c5 2. Nf3"));
    program.click("sidebar-practice");
    wait_for_text(&mut program, "No gaps found.");
    program.ask_to_quit();
    program.wait_for_end();
    let wanted = "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 3. Bc4";
    let text = saved().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains(wanted), "{text}");

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.wait_for("practice-overview");
    let tree = program.accessibility();
    assert!(tree.contains("italian · White"), "{tree}");
    assert!(
        tree.contains("Difficult"),
        "the missed move is remembered: {tree}"
    );
    program.ask_to_quit();
    program.wait_for_end();
}
