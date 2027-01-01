//! Practising openings in a tab: choosing, answering, saving and working on gaps.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicI64;

use kingfisher_app::arrange_tabs::{ActivityKind, TabContent};
use kingfisher_app::explore_position::{ExplorePositionError, MoveStats, PositionStats};
use kingfisher_app::practice_openings::{
    AUTO_NEXT_DELAY, PositionKey, PracticeError, PracticeSettings, PracticeStore, PracticeTime,
    ProgressLoad, RepertoireProgress, RepertoireRef, Timestamp,
};
use shakmaty::{Color, Square};

use super::*;
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation};

const REPERTOIRE: &str = "[White \"Lines\"]\n\n1. e4 e5 (1... c5) 2. Nf3 *\n";

/// Repertoires are read from the window's files; their progress stays in memory.
pub(super) struct FakePractice {
    fs: Arc<MemoryFs>,
    saved: Mutex<BTreeMap<(PathBuf, bool), RepertoireProgress>>,
    fail_write: AtomicBool,
    now: Arc<AtomicI64>,
}

impl FakePractice {
    pub(super) fn new(fs: Arc<MemoryFs>) -> Self {
        Self {
            fs,
            saved: Mutex::default(),
            fail_write: AtomicBool::new(false),
            now: Arc::default(),
        }
    }

    pub(super) fn time(&self) -> Arc<dyn Fn() -> PracticeTime + Send + Sync> {
        let now = Arc::clone(&self.now);
        Arc::new(move || PracticeTime::utc(Timestamp(now.load(Ordering::SeqCst))))
    }

    /// How many cards of the repertoire at `path` were answered and written.
    fn answered(&self, path: &Path) -> usize {
        let saved = lock(&self.saved);
        let files = saved.iter().filter(|((file, _), _)| file == path);
        files
            .flat_map(|(_, progress)| progress.cards.values())
            .filter(|card| card.reviews > 0)
            .count()
    }
}

impl PracticeStore for FakePractice {
    fn read_repertoire(&self, path: &Path) -> Result<String, PracticeError> {
        self.fs.text(path).ok_or_else(|| PracticeError::Read {
            path: path.to_path_buf(),
            source: std::io::ErrorKind::NotFound.into(),
        })
    }

    fn load_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        _: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        let key = (
            repertoire.path.to_path_buf(),
            repertoire.color == Color::Black,
        );
        Ok(ProgressLoad {
            progress: lock(&self.saved).get(&key).cloned().unwrap_or_default(),
            notice: None,
        })
    }

    fn save_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        if self.fail_write.load(Ordering::SeqCst) {
            return Err(PracticeError::ReadOnly(repertoire.path.to_path_buf()));
        }
        let key = (
            repertoire.path.to_path_buf(),
            repertoire.color == Color::Black,
        );
        lock(&self.saved).insert(key, progress.clone());
        Ok(())
    }
}

fn click(visual: &mut VisualTestContext, harness: &Harness, id: &str) {
    draw(visual);
    click_debug(visual, id);
    settle(visual, harness);
    draw(visual);
}

fn shows(visual: &mut VisualTestContext, id: &'static str) -> bool {
    draw(visual);
    visual.debug_bounds(id).is_some()
}

fn repertoire(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.path(name);
    harness.fs.put(&path, REPERTOIRE);
    path
}

/// Opens a practice tab from the start page and chooses `path` in it.
fn practice(visual: &mut VisualTestContext, harness: &Harness, path: &Path) {
    settle(visual, harness);
    click(visual, harness, "start-practice");
    choose(visual, harness, path);
    assert!(shows(visual, "practice-overview"));
}

fn choose(visual: &mut VisualTestContext, harness: &Harness, path: &Path) {
    harness
        .prompts
        .push_paths(Ok(Some(vec![path.to_path_buf()])));
    click(visual, harness, "practice-choose-file");
    settle(visual, harness);
}

fn play(visual: &mut VisualTestContext, harness: &Harness, squares: [&str; 2]) {
    for square in squares {
        draw(visual);
        let board = visual.debug_bounds("enter-move-hit").expect("board");
        let side = f32::from(board.size.width);
        let geometry = BoardGeometry::new(side, BoardOrientation::WhiteBottom);
        let square: Square = square.parse().expect("square");
        let (x, y) = geometry.square_center(square).expect("square centre");
        let point = board.origin + gpui::point(gpui::px(x), gpui::px(y));
        visual.simulate_click(point, Modifiers::none());
    }
    settle(visual, harness);
    draw(visual);
}

fn wait(visual: &mut VisualTestContext, harness: &Harness, time: Duration) {
    harness.clock.advance(time);
    visual.executor().advance_clock(time);
    settle(visual, harness);
    draw(visual);
}

fn active_line(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) -> usize {
    workspace_click(handle, visual, |ws, _| {
        let tab = ws.tabs.active_tab().expect("tab");
        let game = tab.content().as_game().expect("game tab");
        game.tree().depth(game.selected()).expect("depth")
    })
}

#[gpui::test]
async fn a_correct_answer_is_heard_written_and_followed_by_the_next_card(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    visual.simulate_keystrokes("p");
    settle(visual, &harness);
    play(visual, &harness, ["e2", "e4"]);
    assert!(a11y(visual).contains("Correct: e4."));
    assert_eq!(harness.practice.answered(&path), 1, "written at once");
    assert_eq!(lock(&harness.sound.requests).len(), 1);

    // Behind another tab the card stays; on return the wait begins again.
    click(visual, &harness, "sidebar-files");
    wait(visual, &harness, AUTO_NEXT_DELAY * 2);
    click(visual, &harness, "sidebar-practice");
    assert!(a11y(visual).contains("Correct: e4."));
    wait(visual, &harness, AUTO_NEXT_DELAY);
    let tree = a11y(visual);
    assert!(tree.contains("Line: 1. e4 e5"), "{tree}");

    play(visual, &harness, ["b1", "c3"]);
    wait(visual, &harness, AUTO_NEXT_DELAY * 2);
    assert!(
        a11y(visual).contains("Wrong move: Nc3."),
        "waits for the user"
    );
}

#[gpui::test]
async fn a_gap_opens_the_repertoire_file_where_the_answer_is_missing(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    assert!(a11y(visual).contains("1. e4 c5"));
    click(visual, &harness, "practice-gap-0");
    settle(visual, &harness);
    assert_eq!(active_line(&handle, visual), 2);
    assert!(a11y(visual).contains("c5"));

    // The game is open already: the same tab comes back at the position.
    visual.simulate_keystrokes("home");
    assert_eq!(active_line(&handle, visual), 0);
    click(visual, &harness, "sidebar-practice");
    click(visual, &harness, "practice-gap-0");
    settle(visual, &harness);
    assert_eq!(active_line(&handle, visual), 2);
    let tabs = workspace_click(&handle, visual, |ws, _| ws.tabs.len());
    assert_eq!(tabs, 2);

    // An answer added in the file closes the gap in the overview.
    harness
        .fs
        .put(&path, "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *\n");
    click(visual, &harness, "sidebar-practice");
    settle(visual, &harness);
    assert!(a11y(visual).contains("No gaps found."));
}

#[gpui::test]
async fn a_gap_that_left_the_file_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    harness.fs.put(&path, "1. d4 *\n");
    click(visual, &harness, "practice-gap-0");
    assert!(a11y(visual).contains("This position is no longer in"));
    clear_problems(&handle, visual);
    harness.fs.remove(&path);
    click(visual, &harness, "practice-gap-0");
    let problems = workspace_click(&handle, visual, |ws, _| ws.problems.len());
    assert_eq!(problems, 1);
    clear_problems(&handle, visual);
    harness.jobs.drop_next_job();
    click(visual, &harness, "practice-gap-0");
    let problems = workspace_click(&handle, visual, |ws, _| ws.problems.len());
    assert_eq!(problems, 1);
}

#[gpui::test]
async fn one_repertoire_is_practised_in_one_tab_and_comes_back_after_a_restart(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    practice(&mut visual, &harness, &path);
    click(&mut visual, &harness, "practice-color-black");
    settle(&mut visual, &harness);
    assert!(a11y(&mut visual).contains("lines · Black"));
    let first = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active());
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    click(&mut visual, &harness, "start-practice");
    assert!(
        shows(&mut visual, "choose-repertoire-view"),
        "in use elsewhere"
    );
    choose(&mut visual, &harness, &path);
    let active = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active());
    assert_eq!(active, first);
    wait(&mut visual, &harness, Duration::from_secs(5));
    visual.simulate_close();
    settle(&mut visual, &harness);
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);

    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        let content = ws.tabs.active_tab().map(|tab| tab.content());
        matches!(
            content,
            Some(TabContent::Activity(ActivityKind::PracticeOpenings))
        )
    }));
    assert!(a11y(&mut visual).contains("lines · Black"));
}

#[gpui::test]
async fn the_choice_reports_problems_and_forgets_repertoires(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    settle(visual, &harness);
    click(visual, &harness, "start-practice");
    choose(visual, &harness, &harness.path("gone.pgn"));
    assert!(shows(visual, "practice-choose-problem"));
    harness.jobs.drop_next_job();
    choose(visual, &harness, &path);
    assert!(a11y(visual).contains("Reading or saving stopped unexpectedly."));
    harness.prompts.push_paths(Err("no dialog".to_owned()));
    click(visual, &harness, "practice-choose-file");
    let problems = workspace_click(&handle, visual, |ws, _| ws.problems.len());
    assert_eq!(problems, 1);
    clear_problems(&handle, visual);
    harness.prompts.push_paths(Ok(None));
    click(visual, &harness, "practice-choose-file");
    choose(visual, &harness, &path);
    click(visual, &harness, "practice-button-ChooseRepertoire");
    assert!(shows(visual, "practice-recent-0"));
    click(visual, &harness, "practice-recent-0");
    settle(visual, &harness);
    assert!(shows(visual, "practice-overview"));
    click(visual, &harness, "practice-button-ChooseRepertoire");
    click(visual, &harness, "practice-forget-0");
    assert!(!shows(visual, "practice-recent-0"));
    assert!(harness.fs.text(&path).is_some(), "the file stays");
}

#[gpui::test]
async fn unsaved_answers_hold_back_quitting_until_they_are_written(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    practice(&mut visual, &harness, &path);
    click(&mut visual, &harness, "practice-button-Practice");
    harness.practice.fail_write.store(true, Ordering::SeqCst);
    play(&mut visual, &harness, ["e2", "e4"]);
    assert!(shows(&mut visual, "practice-save-error"));
    click(&mut visual, &harness, "practice-button-RetrySave");
    assert!(shows(&mut visual, "practice-save-error"));
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    assert!(shows(&mut visual, "decision-dialog"));
    harness.practice.fail_write.store(false, Ordering::SeqCst);
    click_debug(&mut visual, "dialog-choice-retry");
    settle(&mut visual, &harness);
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(harness.practice.answered(&path), 1);
}

#[gpui::test]
async fn closing_the_tab_writes_the_last_answer_or_reports_its_loss(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    click(visual, &harness, "practice-button-Practice");
    harness.jobs.drop_next_job();
    play(visual, &harness, ["e2", "e4"]);
    assert!(a11y(visual).contains("Reading or saving stopped unexpectedly."));
    assert_eq!(harness.practice.answered(&path), 0);
    visual.simulate_keystrokes("ctrl-w");
    settle(visual, &harness);
    assert_eq!(harness.practice.answered(&path), 1, "tried once more");

    visual.simulate_keystrokes("ctrl-t");
    settle(visual, &harness);
    click(visual, &harness, "start-practice");
    assert!(
        shows(visual, "practice-overview"),
        "the last one opens again"
    );
    click(visual, &harness, "practice-button-Practice");
    harness.practice.fail_write.store(true, Ordering::SeqCst);
    play(visual, &harness, ["g1", "f3"]);
    visual.simulate_keystrokes("ctrl-w");
    settle(visual, &harness);
    let problems = workspace_click(&handle, visual, |ws, _| ws.problems.len());
    assert_eq!(problems, 1);
}

#[gpui::test]
async fn the_files_page_practises_a_repertoire_and_a_rename_is_followed(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.path("games");
    let path = games.join("lines.pgn");
    harness.fs.put(&path, REPERTOIRE);
    harness.shelf.set_entries(vec![
        test_entry("game.pgn", "game", FileKind::Game, Vec::new()),
        test_entry("lines.pgn", "lines", FileKind::Repertoire, Vec::new()),
    ]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    settle(visual, &harness);
    click(visual, &harness, "sidebar-files");
    click(visual, &harness, "file-row-0");
    click(visual, &harness, "files-practice");
    assert!(
        shows(visual, "files-page"),
        "a single game is no repertoire"
    );
    click(visual, &harness, "file-row-1");
    click(visual, &harness, "files-practice");
    settle(visual, &harness);
    assert!(a11y(visual).contains("lines · White"));
    click(visual, &harness, "sidebar-files");
    click(visual, &harness, "files-practice");
    let tabs = workspace_click(&handle, visual, |ws, _| ws.activities.len());
    assert_eq!(tabs, 1);

    let renamed = games.join("main.pgn");
    harness.fs.put(&renamed, REPERTOIRE);
    harness.fs.remove(&path);
    workspace_click(&handle, visual, {
        let (from, to) = (path.clone(), renamed);
        move |ws, cx| ws.rename_practised(&from, &to, cx)
    });
    click(visual, &harness, "sidebar-files");
    click(visual, &harness, "sidebar-practice");
    settle(visual, &harness);
    assert!(a11y(visual).contains("main · White"));
    assert!(!shows(visual, "practice-open-error"));
    let known = workspace_click(&handle, visual, |ws, _| ws.last_repertoire());
    assert_eq!(known, None, "open under its new name");
}

#[gpui::test]
async fn cards_become_due_while_the_overview_is_open(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, "1. e4 *\n");
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    click(visual, &harness, "practice-button-Practice");
    play(visual, &harness, ["e2", "e4"]);
    wait(visual, &harness, AUTO_NEXT_DELAY);
    assert!(shows(visual, "practice-result"));
    visual.simulate_keystrokes("escape");
    assert!(shows(visual, "practice-nothing-due"));
    let hour = Duration::from_secs(3600);
    harness.practice.now.store(3_600_000, Ordering::SeqCst);
    wait(visual, &harness, hour);
    assert!(!shows(visual, "practice-nothing-due"));
    assert!(a11y(visual).contains("Due: 1"));
}

#[gpui::test]
async fn a_lost_reload_is_shown_in_the_overview(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    harness.jobs.drop_next_job();
    click(visual, &harness, "practice-color-black");
    assert!(shows(visual, "practice-open-error"));
    assert!(a11y(visual).contains("lines · White"));
}

#[gpui::test]
async fn a_repertoire_that_opens_late_leaves_the_keys_to_what_is_shown(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    let focused = |visual: &mut VisualTestContext| {
        draw(visual);
        visual.update(|window, cx| window.focused(cx))
    };
    settle(visual, &harness);
    click(visual, &harness, "start-practice");
    let choice = focused(visual);
    choose(visual, &harness, &path);
    assert_ne!(focused(visual), choice, "the overview takes the keys");

    // Each time the repertoire is opened again while the user is elsewhere.
    for elsewhere in ["ctrl-t", "ctrl-shift-f"] {
        click(visual, &harness, "sidebar-practice");
        click(visual, &harness, "practice-button-ChooseRepertoire");
        draw(visual);
        click_debug(visual, "practice-recent-0");
        visual.simulate_keystrokes(elsewhere);
        visual.update(|window, cx| window.focus_next(cx));
        let before = focused(visual);
        settle(visual, &harness);
        assert_eq!(focused(visual), before, "{elsewhere}");
    }
}

#[gpui::test]
async fn another_repertoire_gets_its_own_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let first = repertoire(&harness, "lines.pgn");
    let second = repertoire(&harness, "more.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &first);
    visual.simulate_keystrokes("ctrl-t");
    settle(visual, &harness);
    click(visual, &harness, "start-practice");
    choose(visual, &harness, &second);
    assert!(a11y(visual).contains("more · White"));
    let tabs = workspace_click(&handle, visual, |ws, _| ws.activities.len());
    assert_eq!(tabs, 2);
}

#[gpui::test]
async fn a_renamed_repertoire_is_still_known_after_a_restart(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    let renamed = repertoire(&harness, "main.pgn");
    workspace_click(&handle, visual, |ws, cx| {
        ws.rename_practised(&path, &renamed, cx)
    });
    settle(visual, &harness);
    let (settings, _) = PracticeSettings::load(harness.choices.as_ref());
    let known: Vec<_> = settings.recent().iter().map(|known| known.path()).collect();
    assert_eq!(known, [renamed.as_path()]);
}

#[gpui::test]
async fn a_gap_is_shown_in_a_file_tab_that_was_not_loaded_yet(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    practice(&mut visual, &harness, &path);
    click(&mut visual, &harness, "practice-gap-0");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("home");
    click(&mut visual, &harness, "sidebar-practice");
    wait(&mut visual, &harness, Duration::from_secs(5));
    visual.simulate_close();
    settle(&mut visual, &harness);

    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    let visual = &mut visual;
    settle(visual, &restarted);
    let waiting = workspace_click(&handle, visual, |ws, _| {
        let mut tabs = ws.tabs.tabs().iter();
        tabs.any(|tab| matches!(tab.content(), TabContent::Pending(_)))
    });
    assert!(waiting, "the file is not loaded yet");
    click(visual, &restarted, "practice-gap-0");
    settle(visual, &restarted);
    assert_eq!(active_line(&handle, visual), 2);
}

/// The moves of the last test games from the starting position and after 1. e4.
fn counted(position: &shakmaty::Chess, moves: &[(&str, u64)]) -> PositionStats {
    let stats = moves.iter().map(|(san, games)| MoveStats {
        chess_move: san
            .parse::<shakmaty::san::San>()
            .expect("san")
            .to_move(position)
            .expect("legal"),
        san: (*san).to_owned(),
        games: *games,
        white_wins: 0,
        draws: *games,
        black_wins: 0,
        average_rating: None,
        last_year: None,
    });
    PositionStats {
        total: moves.iter().map(|(_, games)| games).sum(),
        moves: stats.collect(),
    }
}

fn after_e4() -> shakmaty::Chess {
    use shakmaty::Position as _;
    let start = shakmaty::Chess::default();
    let e4 = "e4".parse::<shakmaty::san::San>().expect("san");
    let e4 = e4.to_move(&start).expect("legal");
    start.play(e4).expect("legal")
}

fn masters(harness: &Harness) -> PathBuf {
    let path = harness.dir.join("databases/masters.kfdb");
    let info = super::store_databases::default_info("Masters", 9);
    harness
        .databases
        .add_database(path.clone(), info, Vec::new());
    path
}

#[gpui::test]
async fn games_of_a_database_reveal_replies_the_repertoire_does_not_know(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let database = masters(&harness);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    let games = counted(&after_e4(), &[("e6", 700), ("c5", 1200)]);
    harness.databases.push_explore(Ok(games));
    click(visual, &harness, "practice-gap-compare");
    let asked = harness.databases.explore_requests();
    assert!(!asked.is_empty() && asked.iter().all(|asked| *asked == database));
    let tree = a11y(visual);
    assert!(tree.contains("1. e4 c5 — 1,200 games"), "{tree}");
    assert!(tree.contains("1. e4 e6 — 700 games"), "{tree}");
    assert!(tree.contains("Including common replies in masters"));

    // The unknown reply is added where it belongs: after 1. e4.
    click(visual, &harness, "practice-gap-1");
    settle(visual, &harness);
    assert_eq!(active_line(&handle, visual), 1);

    // Back in the overview the result is still there.
    click(visual, &harness, "sidebar-practice");
    settle(visual, &harness);
    assert!(a11y(visual).contains("1. e4 e6 — 700 games"));
}

#[gpui::test]
async fn a_comparison_without_a_database_or_with_a_broken_one_says_so(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    click(visual, &harness, "practice-gap-compare");
    assert!(a11y(visual).contains("There is no database to compare with."));
    clear_problems(&handle, visual);

    let database = masters(&harness);
    workspace_click(&handle, visual, |ws, cx| {
        ws.set_explorer_database(Some(database.clone()), cx);
    });
    settle(visual, &harness);
    let locked = ExplorePositionError::Locked(database);
    harness.databases.push_explore(Err(locked));
    click(visual, &harness, "practice-gap-compare");
    let problems = |visual: &mut VisualTestContext| {
        workspace_click(&handle, visual, |ws, _| ws.problems.len())
    };
    assert_eq!(problems(visual), 1);
    assert!(shows(visual, "practice-gap-compare"), "can be tried again");
    clear_problems(&handle, visual);
    harness.jobs.drop_next_job();
    click(visual, &harness, "practice-gap-compare");
    assert_eq!(problems(visual), 1);
    assert!(shows(visual, "practice-gap-compare"));
}

#[gpui::test]
async fn a_running_comparison_can_be_stopped(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = repertoire(&harness, "lines.pgn");
    masters(&harness);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    let visual = &mut visual;
    practice(visual, &harness, &path);
    draw(visual);
    click_debug(visual, "practice-gap-compare");
    draw(visual);
    assert!(a11y(visual).contains("Counting games: 0 of 2 positions"));
    click_debug(visual, "practice-gap-stop");
    settle(visual, &harness);
    assert!(harness.databases.explore_requests().is_empty());
    assert!(shows(visual, "practice-gap-compare"));
    assert!(!a11y(visual).contains("Including common replies"));
    let problems = workspace_click(&handle, visual, |ws, _| ws.problems.len());
    assert_eq!(problems, 0);
}
