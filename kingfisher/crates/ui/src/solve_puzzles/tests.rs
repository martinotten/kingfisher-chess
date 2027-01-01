//! Tests of the puzzle solving view wired to the real app flow.

#![allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::excessive_nesting,
    clippy::field_reassign_with_default,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "view tests drive complete solving journeys through real key and click events"
)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleAnswer, NextPuzzleQuery, OpenedPuzzleDatabase, Puzzle, PuzzleAction,
    PuzzleDatabaseHandle, PuzzleDatabaseInfo, PuzzleDatabasePort, PuzzleEffect, PuzzleId,
    PuzzleSessionPort, PuzzleTabPhase, Rating, RatingRange, SolvePuzzles, SolvePuzzlesError,
    ThemeCount,
};
use shakmaty::Square;

use super::connect_puzzles::PuzzleUpdate;
use super::{PuzzleAccess, SolvePuzzlesEvent, SolvePuzzlesView};

/// How long the flow shows the move of the opponent.
const OPPONENT_ANIMATION_MS: u64 = 220;
use crate::apply_theme::{ThemeMode, ThemeSettings, apply_theme};
use crate::draw_board::{BoardGeometry, Orientation};
use crate::translate_text::Language;
use kingfisher_app::remember_choice::{ChoiceStore, MemoryStore};

struct FakeDatabase {
    puzzles: Arc<Mutex<Vec<Puzzle>>>,
}

struct FakeHandle {
    puzzles: Arc<Mutex<Vec<Puzzle>>>,
}

impl FakeDatabase {
    fn new(puzzles: Vec<Puzzle>) -> Arc<Self> {
        Arc::new(Self {
            puzzles: Arc::new(Mutex::new(puzzles)),
        })
    }

    fn info(&self) -> PuzzleDatabaseInfo {
        let puzzles = self.puzzles.lock().unwrap();
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        let mut min = None;
        let mut max = None;
        for puzzle in puzzles.iter() {
            min = Some(min.map_or(puzzle.rating, |value: Rating| value.min(puzzle.rating)));
            max = Some(max.map_or(puzzle.rating, |value: Rating| value.max(puzzle.rating)));
            for theme in &puzzle.themes {
                *counts.entry(theme.clone()).or_insert(0) += 1;
            }
        }
        PuzzleDatabaseInfo {
            puzzle_count: puzzles.len() as u64,
            rating_range: min.zip(max).map(|(min, max)| RatingRange { min, max }),
            themes: counts
                .into_iter()
                .map(|(name, count)| ThemeCount { name, count })
                .collect(),
        }
    }
}

impl PuzzleDatabasePort for FakeDatabase {
    fn open(
        &self,
        _database: &std::path::Path,
        cancel: &Cancel,
    ) -> Result<OpenedPuzzleDatabase, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        Ok(OpenedPuzzleDatabase {
            info: self.info(),
            handle: Arc::new(FakeHandle {
                puzzles: Arc::clone(&self.puzzles),
            }),
        })
    }

    fn delete_database(&self, _database: &std::path::Path) -> Result<(), SolvePuzzlesError> {
        self.puzzles.lock().unwrap().clear();
        Ok(())
    }
}

impl PuzzleDatabaseHandle for FakeHandle {
    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
        cancel: &Cancel,
    ) -> Result<NextPuzzleAnswer, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let puzzles = self.puzzles.lock().unwrap();
        let matching: Vec<&Puzzle> = puzzles
            .iter()
            .filter(|puzzle| {
                puzzle.rating >= query.filter.range.min
                    && puzzle.rating <= query.filter.range.max
                    && query
                        .filter
                        .themes
                        .iter()
                        .all(|wanted| puzzle.themes.iter().any(|theme| theme == wanted))
            })
            .collect();
        if query.cursor >= matching.len() as u64 {
            return Ok(NextPuzzleAnswer::Exhausted {
                match_count: matching.len() as u64,
            });
        }
        let puzzle = matching
            .get(query.cursor as usize)
            .map(|puzzle| (*puzzle).clone())
            .ok_or_else(|| SolvePuzzlesError::DatabaseFailed("missing".into()))?;
        Ok(NextPuzzleAnswer::Puzzle(NextPuzzle {
            puzzle,
            next_cursor: query.cursor + 1,
        }))
    }
}

#[derive(Default)]
struct FakeSessions {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    fail_write: AtomicBool,
}

impl PuzzleSessionPort for FakeSessions {
    fn read_session(
        &self,
        database: &std::path::Path,
    ) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
        Ok(self
            .files
            .lock()
            .unwrap()
            .get(&database.display().to_string())
            .cloned())
    }

    fn quarantine_session(
        &self,
        database: &std::path::Path,
    ) -> Result<std::path::PathBuf, SolvePuzzlesError> {
        self.files
            .lock()
            .unwrap()
            .remove(&database.display().to_string());
        Ok(database.with_extension("unreadable"))
    }

    fn write_session(
        &self,
        database: &std::path::Path,
        bytes: &[u8],
    ) -> Result<(), SolvePuzzlesError> {
        if self.fail_write.load(Ordering::SeqCst) {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        self.files
            .lock()
            .unwrap()
            .insert(database.display().to_string(), bytes.to_vec());
        Ok(())
    }

    fn delete_session(&self, database: &std::path::Path) -> Result<(), SolvePuzzlesError> {
        self.files
            .lock()
            .unwrap()
            .remove(&database.display().to_string());
        Ok(())
    }
}

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn puzzle(id: &str, moves: &str, rating: u16, themes: &[&str]) -> Puzzle {
    Puzzle {
        id: PuzzleId::new(id),
        fen: START_FEN.to_owned(),
        moves: moves.to_owned(),
        rating: Rating::new(rating),
        rating_deviation: 50,
        popularity: 80,
        nb_plays: 100,
        themes: themes.iter().map(|theme| (*theme).to_owned()).collect(),
    }
}

fn standard(id: &str, moves: &str) -> Puzzle {
    puzzle(id, moves, 1200, &["mate"])
}

fn pump_effects(flow: &mut SolvePuzzles, effects: Vec<PuzzleEffect>, now: Duration) -> Vec<String> {
    let mut queue: std::collections::VecDeque<PuzzleEffect> = effects.into();
    let mut pgns = Vec::new();
    while let Some(effect) = queue.pop_front() {
        match effect {
            PuzzleEffect::Open(request) => {
                let result = request.run(&Cancel::new());
                queue.extend(flow.apply(PuzzleAction::OpenResult(Box::new(result)), now));
            }
            PuzzleEffect::Next(request) => {
                let result = request.run(&Cancel::new());
                queue.extend(flow.apply(PuzzleAction::NextResult(Box::new(result)), now));
            }
            PuzzleEffect::Delete(request) => {
                let result = request.run(&Cancel::new());
                queue.extend(flow.apply(PuzzleAction::DeleteResult(result), now));
            }
            PuzzleEffect::Write(request) => {
                let result = request.run();
                queue.extend(flow.apply(PuzzleAction::WriteResult(result), now));
            }
            PuzzleEffect::SaveSettings(request) => {
                let result = request.run();
                queue.extend(flow.apply(PuzzleAction::SettingsSaveResult(result), now));
            }
            PuzzleEffect::OpenGame { pgn } => pgns.push(pgn),
        }
    }
    pgns
}

struct Harness {
    flow: Rc<RefCell<SolvePuzzles>>,
    sessions: Arc<FakeSessions>,
    store: Arc<MemoryStore>,
    clock: Rc<Cell<Duration>>,
    events: Rc<RefCell<Vec<SolvePuzzlesEvent>>>,
    pgns: Rc<RefCell<Vec<String>>>,
    open_path: std::path::PathBuf,
}

impl Harness {
    fn new(_cx: &mut TestAppContext, puzzles: Vec<Puzzle>, preopen: bool) -> Self {
        let database = FakeDatabase::new(puzzles);
        let sessions = Arc::new(FakeSessions::default());
        let store = Arc::new(MemoryStore::default());
        let flow = Rc::new(RefCell::new(
            SolvePuzzles::new(database, sessions.clone()).with_store(store.clone()),
        ));
        let clock = Rc::new(Cell::new(Duration::ZERO));
        let open_path = std::path::PathBuf::from("/tmp/ui-puzzles.duckdb");
        if preopen {
            let mut guard = flow.borrow_mut();
            let effects = guard.apply(
                PuzzleAction::OpenDatabase(open_path.clone()),
                Duration::ZERO,
            );
            pump_effects(&mut guard, effects, Duration::ZERO);
        }
        Self {
            flow,
            sessions,
            store,
            clock,
            events: Rc::new(RefCell::new(Vec::new())),
            pgns: Rc::new(RefCell::new(Vec::new())),
            open_path,
        }
    }

    fn access(&self) -> PuzzleAccess {
        let flow_reader = Rc::clone(&self.flow);
        let flow_writer = Rc::clone(&self.flow);
        let clock = Rc::clone(&self.clock);
        PuzzleAccess::new(
            move |_| Some(flow_reader.borrow().snapshot()),
            move |_| clock.get(),
            move |_, action, now| {
                let mut guard = flow_writer.borrow_mut();
                let effects = guard.apply(action, now);
                let pgns = pump_effects(&mut guard, effects, now);
                Some(PuzzleUpdate {
                    snapshot: guard.snapshot(),
                    open_game: pgns.into_iter().next(),
                })
            },
        )
    }
}

fn open_view<'a>(
    cx: &'a mut TestAppContext,
    harness: &Harness,
) -> (Entity<SolvePuzzlesView>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let access = harness.access();
    let events = Rc::clone(&harness.events);
    let pgns = Rc::clone(&harness.pgns);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let open_path = harness.open_path.clone();
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = SolvePuzzlesView::new(access, cx);
        view.set_event_handler(move |event, _app| {
            events.borrow_mut().push(event.clone());
            match event {
                SolvePuzzlesEvent::ChooseDatabase => {
                    let now = clock.get();
                    let mut guard = flow.borrow_mut();
                    let effects = guard.apply(PuzzleAction::OpenDatabase(open_path.clone()), now);
                    let _ = pump_effects(&mut guard, effects, now);
                }
                SolvePuzzlesEvent::OpenGame { pgn } => pgns.borrow_mut().push(pgn),
                _ => {}
            }
        });
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.simulate_resize(size(px(1100.0), px(1000.0)));
    settle(&view, visual);
    (view, visual)
}

fn settle(view: &Entity<SolvePuzzlesView>, visual: &mut VisualTestContext) {
    for _ in 0..4 {
        visual.run_until_parked();
        visual.update(|window, _| window.refresh());
        let _ = view;
    }
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn click(visual: &mut VisualTestContext, id: &'static str) {
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("no bounds for {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
}

fn click_square(visual: &mut VisualTestContext, orientation: Orientation, square: &str) {
    let bounds = visual.debug_bounds("enter-move-hit").expect("board bounds");
    let side = f32::from(bounds.size.width);
    let geometry = BoardGeometry::new(side, orientation);
    let square: Square = square.parse().expect("square");
    let (x, y) = geometry.square_center(square).expect("square center");
    visual.simulate_click(
        point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
        Modifiers::none(),
    );
}

fn advance(
    view: &Entity<SolvePuzzlesView>,
    visual: &mut VisualTestContext,
    clock: &Rc<Cell<Duration>>,
    millis: u64,
) {
    let step = Duration::from_millis(millis);
    clock.set(clock.get() + step);
    visual.executor().advance_clock(step);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    let _ = view;
}

fn focus_handle(
    view: &Entity<SolvePuzzlesView>,
    visual: &mut VisualTestContext,
) -> gpui::FocusHandle {
    view.read_with(visual, |view, _| view.root_focus.clone())
}

#[gpui::test]
fn no_database_page_offers_import_and_open_and_reports_both_events(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("p1", "e2e4 e7e5")], false);
    let events = Rc::clone(&harness.events);
    let (view, visual) = open_view(cx, &harness);
    assert!(visual.debug_bounds("solve-no-database").is_some());
    let tree = a11y(visual);
    assert!(tree.contains("Puzzles"));
    assert!(tree.contains("Get puzzles"));
    assert!(tree.contains("Open database"));
    click(visual, "solve-import");
    click(visual, "solve-open-database");
    settle(&view, visual);
    assert_eq!(
        *events.borrow(),
        vec![
            SolvePuzzlesEvent::ImportList,
            SolvePuzzlesEvent::ChooseDatabase
        ]
    );
    assert!(visual.debug_bounds("solve-no-database").is_some());
}

#[gpui::test]
fn keyboard_only_journey_opens_solves_hints_replays_analyses_and_continues(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new(
        cx,
        vec![
            puzzle("p1", "e2e4 e7e5", 1200, &["mate"]),
            puzzle("p2", "d2d4 d7d5", 1300, &["endgame"]),
        ],
        false,
    );
    let events = Rc::clone(&harness.events);
    let pgns = Rc::clone(&harness.pgns);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    let handle = focus_handle(&view, visual);
    visual.update(|window, cx| window.focus(&handle, cx));
    visual.update(|window, cx| window.focus_next(cx));
    visual.update(|window, cx| window.focus_next(cx));
    visual.simulate_keystrokes("enter");
    view.update(visual, |view, cx| view.reload(cx));
    settle(&view, visual);
    assert!(
        events
            .borrow()
            .iter()
            .any(|event| matches!(event, SolvePuzzlesEvent::ChooseDatabase)),
        "events: {:?}",
        events.borrow()
    );
    assert_eq!(
        flow.borrow().snapshot().board.as_ref().map(|b| &b.id),
        Some(&PuzzleId::new("p1"))
    );
    if flow.borrow().snapshot().opponent_moving {
        advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    }
    let board_handle = view.read_with(visual, |view, cx| view.board.read(cx).focus_handle(cx));
    visual.update(|window, cx| window.focus(&board_handle, cx));
    visual.simulate_keystrokes("space");
    visual.simulate_input("e7e5");
    visual.simulate_keystrokes("enter");
    settle(&view, visual);
    assert_eq!(flow.borrow().snapshot().progress.solved, 1);
    let tree = a11y(visual);
    assert!(tree.contains("Solved!"));
    assert!(tree.contains("Black to move") || tree.contains("White to move"));
    // N loads the next puzzle, H cycles the two hints and S reveals the solution.
    visual.simulate_keystrokes("n");
    settle(&view, visual);
    assert_eq!(
        flow.borrow().snapshot().board.as_ref().map(|b| &b.id),
        Some(&PuzzleId::new("p2"))
    );
    if flow.borrow().snapshot().opponent_moving {
        advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    }
    visual.update(|window, cx| window.focus(&board_handle, cx));
    visual.simulate_keystrokes("h");
    settle(&view, visual);
    assert_eq!(
        flow.borrow().snapshot().board.as_ref().map(|b| b.hint),
        Some(kingfisher_app::solve_puzzles::HintStep::Piece)
    );
    let piece_tree = a11y(visual);
    assert!(piece_tree.contains("Hint: the piece on"));
    visual.simulate_keystrokes("h");
    settle(&view, visual);
    assert_eq!(
        flow.borrow().snapshot().board.as_ref().map(|b| b.hint),
        Some(kingfisher_app::solve_puzzles::HintStep::Target)
    );
    visual.simulate_keystrokes("s");
    settle(&view, visual);
    assert_eq!(
        flow.borrow()
            .snapshot()
            .board
            .as_ref()
            .and_then(|b| b.outcome),
        Some(kingfisher_app::solve_puzzles::PuzzleOutcome::Failed)
    );
    let solution_tree = a11y(visual);
    assert!(solution_tree.contains("Solution shown"));
    assert!(solution_tree.contains("Solution: 1. d4 d5"));
    // Arrow keys replay the solution.
    visual.simulate_keystrokes("left");
    settle(&view, visual);
    assert_eq!(
        flow.borrow()
            .snapshot()
            .board
            .as_ref()
            .and_then(|b| b.replaying),
        Some(1)
    );
    visual.simulate_keystrokes("home");
    settle(&view, visual);
    assert_eq!(
        flow.borrow()
            .snapshot()
            .board
            .as_ref()
            .and_then(|b| b.replaying),
        Some(0)
    );
    visual.simulate_keystrokes("right");
    visual.simulate_keystrokes("end");
    settle(&view, visual);
    assert_eq!(
        flow.borrow()
            .snapshot()
            .board
            .as_ref()
            .and_then(|b| b.replaying),
        Some(2)
    );
    // A hands the position and solution to a game tab.
    visual.simulate_keystrokes("a");
    settle(&view, visual);
    assert_eq!(pgns.borrow().len(), 1);
    assert!(pgns.borrow()[0].contains("1. d4 d5"));
    // N on the last puzzle reports the exhausted state.
    visual.simulate_keystrokes("n");
    settle(&view, visual);
    assert_eq!(
        flow.borrow().snapshot().phase,
        PuzzleTabPhase::Ended(kingfisher_app::solve_puzzles::EndReason::AllShown)
    );
    let exhausted = a11y(visual);
    assert!(exhausted.contains("All matching puzzles shown"));
    assert!(exhausted.contains("Start over"));
    assert!(exhausted.contains("Filter"));
}

fn fen_puzzle(id: &str, fen: &str, moves: &str, rating: u16, themes: &[&str]) -> Puzzle {
    let mut item = puzzle(id, moves, rating, themes);
    item.fen = fen.to_owned();
    item
}

fn resize(view: &Entity<SolvePuzzlesView>, visual: &mut VisualTestContext, w: f32, h: f32) {
    visual.simulate_resize(size(px(w), px(h)));
    settle(view, visual);
}

fn type_into(
    view: &Entity<SolvePuzzlesView>,
    visual: &mut VisualTestContext,
    which: fn(&SolvePuzzlesView) -> Entity<crate::enter_text::TextInputView>,
    text: &str,
) {
    let handle = view.read_with(visual, |view, cx| {
        let input = which(view);
        input.read(cx).focus_handle(cx)
    });
    visual.update(|window, cx| window.focus(&handle, cx));
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input(text);
}

fn min_input(view: &SolvePuzzlesView) -> Entity<crate::enter_text::TextInputView> {
    view.min_input.clone()
}

fn max_input(view: &SolvePuzzlesView) -> Entity<crate::enter_text::TextInputView> {
    view.max_input.clone()
}

fn theme_input(view: &SolvePuzzlesView) -> Entity<crate::enter_text::TextInputView> {
    view.theme_search.clone()
}

#[gpui::test]
fn clicking_moves_queues_during_animation_and_takes_back_wrong_once(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("p1", "e2e4 e7e5")], true);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    assert!(flow.borrow().snapshot().opponent_moving);
    click_square(visual, Orientation::BlackBottom, "e7");
    click_square(visual, Orientation::BlackBottom, "e5");
    settle(&view, visual);
    assert_eq!(
        flow.borrow().snapshot().queued_move.as_deref(),
        Some("e7e5")
    );
    assert_eq!(flow.borrow().snapshot().progress.solved, 0);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    assert_eq!(flow.borrow().snapshot().progress.solved, 1);

    let wrong_harness = Harness::new(cx, vec![standard("w1", "e2e4 e7e5")], true);
    let wrong_flow = Rc::clone(&wrong_harness.flow);
    let wrong_clock = Rc::clone(&wrong_harness.clock);
    let (wrong_view, visual) = open_view(cx, &wrong_harness);
    advance(&wrong_view, visual, &wrong_clock, OPPONENT_ANIMATION_MS);
    settle(&wrong_view, visual);
    click_square(visual, Orientation::BlackBottom, "e7");
    click_square(visual, Orientation::BlackBottom, "e6");
    settle(&wrong_view, visual);
    let shown = wrong_flow.borrow().snapshot();
    assert!(shown.wrong_move_pending);
    assert_eq!(shown.progress.wrong, 1);
    assert_eq!(shown.history.len(), 1);
    assert_eq!(
        shown.board.as_ref().and_then(|b| b.outcome),
        Some(kingfisher_app::solve_puzzles::PuzzleOutcome::Failed)
    );
    let tree = a11y(visual);
    assert!(tree.contains("Wrong move"));
    advance(&wrong_view, visual, &wrong_clock, 700);
    settle(&wrong_view, visual);
    let back = wrong_flow.borrow().snapshot();
    assert!(!back.wrong_move_pending);
    assert_eq!(back.progress.wrong, 1);
    assert_eq!(back.history.len(), 1);
    assert_eq!(
        back.board.as_ref().and_then(|b| b.outcome),
        Some(kingfisher_app::solve_puzzles::PuzzleOutcome::Failed)
    );
    assert!(a11y(visual).contains("Wrong move. Try again."));
    assert!(visual.debug_bounds("solve-side-to-move").is_some());
    assert!(visual.debug_bounds("solve-solution-line").is_none());

    click_square(visual, Orientation::BlackBottom, "e7");
    click_square(visual, Orientation::BlackBottom, "e5");
    settle(&wrong_view, visual);
    let tree = a11y(visual);
    assert!(!tree.contains("Wrong move"), "{tree}");
    assert!(tree.contains("Solved, but counted as failed"), "{tree}");
    assert!(visual.debug_bounds("solve-side-to-move").is_none());
    assert!(visual.debug_bounds("solve-solution-line").is_some());
    assert_eq!(wrong_flow.borrow().snapshot().progress.wrong, 1);
    assert_eq!(wrong_flow.borrow().snapshot().progress.solved, 0);
}

#[gpui::test]
fn underpromotion_picker_moves_with_the_chosen_piece(cx: &mut TestAppContext) {
    let harness = Harness::new(
        cx,
        vec![fen_puzzle(
            "promo",
            "8/P6k/8/8/8/8/p6K/8 w - - 0 1",
            "a7a8q a2a1n",
            1200,
            &["mate"],
        )],
        true,
    );
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    click_square(visual, Orientation::BlackBottom, "a2");
    click_square(visual, Orientation::BlackBottom, "a1");
    settle(&view, visual);
    assert!(visual.debug_bounds("promotion-knight").is_some());
    click(visual, "promotion-knight");
    settle(&view, visual);
    assert_eq!(flow.borrow().snapshot().progress.solved, 1);
    assert_eq!(
        flow.borrow()
            .snapshot()
            .board
            .as_ref()
            .and_then(|b| b.outcome),
        Some(kingfisher_app::solve_puzzles::PuzzleOutcome::Solved)
    );
}

#[gpui::test]
fn filter_fields_own_their_draft_and_themes_search_and_apply_together(cx: &mut TestAppContext) {
    let harness = Harness::new(
        cx,
        vec![
            puzzle("both", "e2e4 e7e5", 1600, &["fork", "mate"]),
            puzzle("mate-only", "d2d4 d7d5", 1300, &["mate"]),
            puzzle("fork-only", "c2c4 c7c5", 1400, &["fork"]),
        ],
        true,
    );
    let flow = Rc::clone(&harness.flow);
    let (view, visual) = open_view(cx, &harness);
    resize(&view, visual, 1100.0, 1400.0);
    let initial = a11y(visual);
    assert!(initial.contains("1000-1500, all themes"), "{initial}");
    assert!(visual.debug_bounds("solve-rating-inputs").is_none());
    assert!(visual.debug_bounds("solve-setting-hide").is_none());
    click(visual, "solve-filter-toggle");
    settle(&view, visual);
    assert!(view.read_with(visual, |view, _| view.filter_open));
    let before = flow
        .borrow()
        .snapshot()
        .board
        .as_ref()
        .map(|b| b.id.clone());
    assert_eq!(before, Some(PuzzleId::new("mate-only")));
    type_into(&view, visual, min_input, "1550");
    // A redraw or snapshot refresh must not overwrite the typed draft.
    view.update(visual, |view, cx| {
        view.sync_filter_fields(cx);
        cx.notify();
    });
    settle(&view, visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.min_input.read(cx).text()),
        "1550"
    );
    type_into(&view, visual, max_input, "1650");
    type_into(&view, visual, theme_input, "ma");
    settle(&view, visual);
    assert!(visual.debug_bounds("solve-theme-0").is_none());
    assert!(visual.debug_bounds("solve-theme-1").is_some());
    click(visual, "solve-theme-1");
    type_into(&view, visual, theme_input, "for");
    settle(&view, visual);
    click(visual, "solve-theme-0");
    settle(&view, visual);
    click(visual, "solve-filter-apply");
    settle(&view, visual);
    let filtered = flow.borrow().snapshot();
    assert_eq!(filtered.filter.range.min.value(), 1550);
    assert_eq!(filtered.filter.range.max.value(), 1650);
    assert_eq!(filtered.filter.themes.len(), 2);
    assert!(filtered.filter.themes.contains(&"fork".to_owned()));
    assert!(filtered.filter.themes.contains(&"mate".to_owned()));
    assert_eq!(
        filtered.board.as_ref().map(|b| b.id.clone()),
        Some(PuzzleId::new("both"))
    );
    assert_eq!(
        view.read_with(visual, |view, cx| view.min_input.read(cx).text()),
        "1550"
    );
    type_into(&view, visual, min_input, "10");
    type_into(&view, visual, max_input, "20");
    click(visual, "solve-filter-apply");
    settle(&view, visual);
    let empty = flow.borrow().snapshot();
    assert_eq!(
        empty.phase,
        PuzzleTabPhase::Ended(kingfisher_app::solve_puzzles::EndReason::NoMatchingPuzzles)
    );
    let tree = a11y(visual);
    assert!(tree.contains("No puzzles match this filter"));
    assert!(tree.contains("10-20, Mate, Fork"), "{tree}");
    assert!(tree.contains("Fork"), "{tree}");
    assert!(tree.contains("Mate"), "{tree}");
    assert!(tree.contains("Start over"));
    assert!(tree.contains("Filter"));
    // The exhausted filter button reveals the filter and focuses the rating field.
    click(visual, "solve-change-filter");
    settle(&view, visual);
    assert!(visual.update(|window, cx| {
        let handle = view.read(cx).min_input.read(cx).focus_handle(cx);
        handle.contains_focused(window, cx)
    }));
    // Invalid text is reported without changing the flow filter.
    type_into(&view, visual, min_input, "abc");
    click(visual, "solve-filter-apply");
    settle(&view, visual);
    let invalid_tree = a11y(visual);
    assert!(invalid_tree.contains("whole number from 0 to 4000"));
    assert_eq!(flow.borrow().snapshot().filter.range.min.value(), 10);
}

#[gpui::test]
fn hidden_metadata_toggle_history_click_and_save_retry_are_visible(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("p1", "e2e4 e7e5")], true);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    resize(&view, visual, 1100.0, 1400.0);
    click(visual, "solve-filter-toggle");
    settle(&view, visual);
    click(visual, "solve-setting-hide");
    settle(&view, visual);
    assert!(flow.borrow().snapshot().settings.hide_rating);
    assert!(
        harness
            .store
            .read(kingfisher_app::solve_puzzles::SETTINGS_KEY)
            .unwrap()
            .contains("\"hide_rating\":true")
    );
    assert!(visual.debug_bounds("solve-database-path").is_some());
    assert_eq!(
        flow.borrow().snapshot().board.as_ref().unwrap().rating,
        None
    );
    let hidden = a11y(visual);
    assert!(hidden.contains("hidden until solved"), "{hidden}");
    click(visual, "solve-setting-progressive");
    click(visual, "solve-setting-auto-next");
    settle(&view, visual);
    assert!(flow.borrow().snapshot().settings.progressive);
    assert!(flow.borrow().snapshot().settings.auto_next);
    click(visual, "solve-setting-auto-next");
    settle(&view, visual);
    assert!(!flow.borrow().snapshot().settings.auto_next);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    let board_handle = view.read_with(visual, |view, cx| view.board.read(cx).focus_handle(cx));
    visual.update(|window, cx| window.focus(&board_handle, cx));
    visual.simulate_keystrokes("space");
    visual.simulate_input("e7e5");
    visual.simulate_keystrokes("enter");
    settle(&view, visual);
    let revealed = a11y(visual);
    assert!(revealed.contains("Rating: 1200"));
    assert!(revealed.contains("Mate"));
    assert_eq!(flow.borrow().snapshot().progress.solved, 1);
    // Clicking the history row opens that puzzle without counting it again.
    let progress_before = flow.borrow().snapshot().progress;
    let history_before = flow.borrow().snapshot().history.len();
    click(visual, "solve-history-0");
    settle(&view, visual);
    let opened = flow.borrow().snapshot();
    assert_eq!(
        opened.board.as_ref().map(|b| b.id.clone()),
        Some(PuzzleId::new("p1"))
    );
    assert_eq!(opened.progress, progress_before);
    assert_eq!(opened.history.len(), history_before);

    // A failed save shows a notice and retry writes the pending session.
    let retry_harness = Harness::new(cx, vec![standard("s1", "e2e4 e7e5")], true);
    let retry_flow = Rc::clone(&retry_harness.flow);
    let retry_clock = Rc::clone(&retry_harness.clock);
    let retry_sessions = Arc::clone(&retry_harness.sessions);
    let (retry_view, visual) = open_view(cx, &retry_harness);
    advance(&retry_view, visual, &retry_clock, OPPONENT_ANIMATION_MS);
    retry_sessions.fail_write.store(true, Ordering::SeqCst);
    advance(&retry_view, visual, &retry_clock, 300);
    settle(&retry_view, visual);
    let failed = retry_flow.borrow().snapshot();
    assert!(failed.save_error.is_some());
    let failed_tree = a11y(visual);
    assert!(failed_tree.contains("session file could not be accessed"));
    assert!(failed_tree.contains("Retry save"));
    retry_sessions.fail_write.store(false, Ordering::SeqCst);
    click(visual, "solve-save-retry");
    settle(&retry_view, visual);
    assert!(retry_flow.borrow().snapshot().save_error.is_none());
}

#[gpui::test]
fn exhausted_start_over_and_german_dark_light_narrow_layouts_render(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("p1", "e2e4 e7e5")], true);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    let board_handle = view.read_with(visual, |view, cx| view.board.read(cx).focus_handle(cx));
    visual.update(|window, cx| window.focus(&board_handle, cx));
    visual.simulate_keystrokes("space");
    visual.simulate_input("e7e5");
    visual.simulate_keystrokes("enter");
    settle(&view, visual);
    visual.simulate_keystrokes("n");
    settle(&view, visual);
    assert_eq!(
        flow.borrow().snapshot().phase,
        PuzzleTabPhase::Ended(kingfisher_app::solve_puzzles::EndReason::AllShown)
    );
    click(visual, "solve-start-over");
    settle(&view, visual);
    let restarted = flow.borrow().snapshot();
    assert_eq!(restarted.phase, PuzzleTabPhase::Solving);
    assert_eq!(restarted.progress.solved, 0);
    assert_eq!(
        restarted.board.as_ref().map(|b| b.id.clone()),
        Some(PuzzleId::new("p1"))
    );

    // The side panel is 420 px wide on a wide view and stacks on narrow views.
    resize(&view, visual, 1200.0, 1000.0);
    let wide = visual
        .debug_bounds("solve-side-panel")
        .expect("wide side panel");
    let wide_width = f32::from(wide.size.width);
    assert!((wide_width - 420.0).abs() < 2.0, "{wide_width}");
    resize(&view, visual, 420.0, 780.0);
    let narrow = visual
        .debug_bounds("solve-side-panel")
        .expect("narrow side panel");
    assert!(f32::from(narrow.size.width) <= 420.0);
    assert!(f32::from(narrow.origin.x) >= 0.0);
    let board = visual.debug_bounds("puzzle-board").expect("board");
    assert!(f32::from(board.origin.x) >= 0.0);
    resize(&view, visual, 360.0, 720.0);
    let tiny = visual
        .debug_bounds("solve-side-panel")
        .expect("tiny side panel");
    assert!(f32::from(tiny.size.width) <= 360.0);

    // German and dark/light themes keep all content readable.
    visual.update(|_, cx| {
        Language::German.apply(cx);
        apply_theme(
            cx,
            ThemeSettings {
                mode: ThemeMode::Dark,
                ..ThemeSettings::default()
            },
            true,
        );
    });
    view.update(visual, |view, cx| {
        view.sync_board(cx);
        cx.notify();
    });
    settle(&view, visual);
    let german = a11y(visual);
    assert!(german.contains("Puzzles"));
    assert!(german.contains("Nächstes Puzzle"));
    assert!(german.contains("Bewertung"));
    visual.update(|_, cx| {
        apply_theme(
            cx,
            ThemeSettings {
                mode: ThemeMode::Light,
                ..ThemeSettings::default()
            },
            false,
        );
    });
    view.update(visual, |_, cx| cx.notify());
    settle(&view, visual);
    assert!(visual.debug_bounds("solve-side-panel").is_some());
}

#[gpui::test]
fn solved_with_help_keeps_solution_arrows_alive_and_disables_reveal(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("help", "e2e4 e7e5 g1f3 b8c6")], true);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    let root = focus_handle(&view, visual);
    visual.update(|window, cx| window.focus(&root, cx));
    visual.simulate_keystrokes("h");
    visual.simulate_keystrokes("h");
    settle(&view, visual);
    assert_eq!(
        flow.borrow().snapshot().board.as_ref().map(|b| b.hint),
        Some(kingfisher_app::solve_puzzles::HintStep::Target)
    );
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::SubmitMove("e7e5".into()), cx);
        view.dispatch(PuzzleAction::SubmitMove("b8c6".into()), cx);
    });
    settle(&view, visual);
    let solved = flow.borrow().snapshot();
    assert_eq!(
        solved.board.as_ref().and_then(|board| board.outcome),
        Some(kingfisher_app::solve_puzzles::PuzzleOutcome::SolvedWithHelp)
    );
    assert!(solved.can_replay_solution);
    assert!(solved.can_step_back);
    assert!(!solved.can_reveal);
    let commands = view.read_with(visual, |view, _| view.commands(Language::English));
    let reveal = commands
        .iter()
        .find(|command| command.id == super::CommandId::ShowSolution)
        .expect("show solution command");
    assert!(!reveal.enabled);
    visual.update(|window, cx| window.focus(&root, cx));
    visual.simulate_keystrokes("left");
    settle(&view, visual);
    assert_eq!(
        flow.borrow()
            .snapshot()
            .board
            .as_ref()
            .and_then(|board| board.replaying),
        Some(3)
    );
    assert!(flow.borrow().snapshot().can_step_forward);
    assert_eq!(flow.borrow().snapshot().error, None);
    visual.simulate_keystrokes("right");
    settle(&view, visual);
    assert_eq!(
        flow.borrow()
            .snapshot()
            .board
            .as_ref()
            .and_then(|board| board.replaying),
        Some(4)
    );
}

#[gpui::test]
fn save_error_dismiss_button_clears_only_the_save_error(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("both-errors", "e2e4 e7e5")], true);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let sessions = Arc::clone(&harness.sessions);
    let (view, visual) = open_view(cx, &harness);
    resize(&view, visual, 1100.0, 1400.0);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    sessions.fail_write.store(true, Ordering::SeqCst);
    advance(&view, visual, &clock, 300);
    settle(&view, visual);
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::SubmitMove("not-a-move".into()), cx);
    });
    settle(&view, visual);
    let both = flow.borrow().snapshot();
    assert!(both.save_error.is_some());
    assert_eq!(
        both.error,
        Some(kingfisher_app::solve_puzzles::SolvePuzzlesError::IllegalMove)
    );
    let tree = a11y(visual);
    assert!(tree.contains("session file could not be accessed"));
    assert!(tree.contains("not legal here"));
    click(visual, "solve-save-dismiss");
    settle(&view, visual);
    let dismissed = flow.borrow().snapshot();
    assert!(dismissed.save_error.is_none());
    assert_eq!(
        dismissed.error,
        Some(kingfisher_app::solve_puzzles::SolvePuzzlesError::IllegalMove)
    );
    let remaining = a11y(visual);
    assert!(remaining.contains("not legal here"));
    click(visual, "solve-error-dismiss");
    settle(&view, visual);
    assert!(flow.borrow().snapshot().error.is_none());
}

#[gpui::test]
fn owner_clock_keeps_elapsed_time_across_rebuild_and_pause_resume(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("clock", "e2e4 e7e5")], true);
    harness.clock.set(Duration::from_secs(5));
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    let elapsed = view.read_with(visual, |view, cx| {
        let snapshot = view.snapshot().unwrap().clone();
        view.current_elapsed_ms(&snapshot, cx)
    });
    assert_eq!(elapsed, 5_000);
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::FinishOpponentMove, cx);
        view.dispatch(PuzzleAction::Pause, cx);
    });
    let paused = flow.borrow().snapshot();
    assert_eq!(paused.elapsed_ms, 5_000);
    assert!(!paused.clock_running);
    clock.set(Duration::from_secs(20));
    let still_paused = view.read_with(visual, |view, cx| {
        let snapshot = view.snapshot().unwrap().clone();
        view.current_elapsed_ms(&snapshot, cx)
    });
    assert_eq!(still_paused, 5_000);
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::Resume, cx);
    });
    assert!(flow.borrow().snapshot().clock_running);
    clock.set(Duration::from_secs(25));
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::SubmitMove("e7e5".into()), cx);
    });
    let finished = flow.borrow().snapshot();
    assert_eq!(finished.progress.solved, 1);
    assert_eq!(finished.progress.total_time_ms, 10_000);
    assert_eq!(finished.history[0].elapsed_ms, 10_000);
    let _ = clock;
}

#[test]
fn elapsed_time_uses_localized_decimals_and_minutes_from_one_minute() {
    assert_eq!(
        super::render_stats::format_elapsed(Language::English, 6_000),
        "6.0 s"
    );
    assert_eq!(
        super::render_stats::format_elapsed(Language::German, 6_000),
        "6,0 s"
    );
    assert_eq!(
        super::render_stats::format_elapsed(Language::German, 65_000),
        "1:05"
    );
    assert_eq!(
        super::render_stats::format_elapsed(Language::English, 65_999),
        "1:05"
    );
}

#[gpui::test]
async fn solved_current_time_shows_the_needed_time_localized(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("time", "e2e4 e7e5")], true);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    clock.set(Duration::from_secs(5));
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::SubmitMove("e7e5".into()), cx);
    });
    settle(&view, visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.clock_text(cx)),
        "5.0 s"
    );
    visual.update(|_, cx| Language::German.apply(cx));
    view.update(visual, |view, cx| view.reload(cx));
    settle(&view, visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.clock_text(cx)),
        "5,0 s"
    );
}

#[gpui::test]
fn german_solution_controls_stay_inside_the_side_panel(cx: &mut TestAppContext) {
    let moves = "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1 f8e7 f1e1 b7b5 a4b3 d7d6 c2c3 e8g8 h2h3 h7h6 d2d4 f8e8";
    let harness = Harness::new(cx, vec![standard("longest", moves)], true);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    for solver_move in [
        "e7e5", "b8c6", "a7a6", "g8f6", "f8e7", "b7b5", "d7d6", "e8g8", "h7h6", "f8e8",
    ] {
        view.update(visual, |view, cx| {
            view.dispatch(PuzzleAction::SubmitMove(solver_move.into()), cx);
        });
    }
    settle(&view, visual);
    visual.update(|_, cx| Language::German.apply(cx));
    resize(&view, visual, 1280.0, 800.0);
    let card = visual.debug_bounds("solve-side-panel").expect("side panel");
    let theme = crate::apply_theme::Theme::default();
    let padding = theme.spacing.sm;
    let status = visual.debug_bounds("solve-status").expect("status block");
    assert!(
        f32::from(status.size.height) > theme.text.sm * 2.0,
        "status should show result and solution on two lines: {:?}",
        status.size.height
    );
    let limit = f32::from(card.origin.y + card.size.height) - padding;
    for id in ["solve-replay-back", "solve-replay-forward"] {
        let button = visual.debug_bounds(id).expect("replay button");
        let bottom = f32::from(button.origin.y + button.size.height);
        assert!(
            bottom <= limit,
            "{id} bottom {bottom} below card padding {limit} (card bottom {})",
            f32::from(card.origin.y + card.size.height)
        );
    }
    let tree = a11y(visual);
    assert!(!tree.contains("Schwarz am Zug"), "{tree}");
    assert!(tree.contains("Gelöst!"), "{tree}");
    assert!(tree.contains("Lösung: 1. e4 e5"), "{tree}");

    // In a low window the panel scrolls instead of pushing its parts into each other.
    visual.update(|_, cx| {
        let large = ThemeSettings {
            base_font_size: 20.0,
            ..ThemeSettings::default()
        };
        apply_theme(cx, large, false);
    });
    resize(&view, visual, 740.0, 580.0);
    let controls = visual
        .debug_bounds("solve-solution-controls")
        .expect("controls");
    let next = visual.debug_bounds("solve-next").expect("a button");
    assert!(controls.bottom() <= next.top(), "{controls:?} {next:?}");
}

#[test]
fn puzzle_problem_messages_cover_every_error_variant_in_both_languages() {
    let path = PathBuf::from("/tmp/puzzles.duckdb");
    let errors = [
        SolvePuzzlesError::DatabaseNotFound(path.clone()),
        SolvePuzzlesError::NotADatabase(path.clone()),
        SolvePuzzlesError::LegacyDatabase(path.clone()),
        SolvePuzzlesError::Locked(path.clone()),
        SolvePuzzlesError::ReadOnlyFolder(path.clone()),
        SolvePuzzlesError::DiskFull(path.clone()),
        SolvePuzzlesError::SessionStorage(path),
        SolvePuzzlesError::NoDatabase,
        SolvePuzzlesError::InvalidSettings,
        SolvePuzzlesError::NewerDatabase { version: 3 },
        SolvePuzzlesError::DatabaseFailed("detail".into()),
        SolvePuzzlesError::SessionFailed("detail".into()),
        SolvePuzzlesError::SettingsStorage("detail".into()),
        SolvePuzzlesError::IllegalMove,
        SolvePuzzlesError::NotWaiting,
        SolvePuzzlesError::NoPuzzle,
        SolvePuzzlesError::InvalidPuzzle,
        SolvePuzzlesError::Cancelled,
    ];
    for language in [Language::English, Language::German] {
        for error in &errors {
            let problem = super::translate_problems::solve_problem(language, error);
            assert!(!problem.message.is_empty());
            assert!(!problem.action.is_empty());
        }
    }
    assert!(
        super::translate_problems::solve_problem(
            Language::English,
            &SolvePuzzlesError::NewerDatabase { version: 7 }
        )
        .message
        .contains('7')
    );
}

#[gpui::test]
async fn current_time_cell_ticks_once_per_second_and_stops_when_paused(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("clock", "e2e4 e7e5")], true);
    let clock = Rc::clone(&harness.clock);
    let flow = Rc::clone(&harness.flow);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    advance(&view, visual, &clock, 80);
    settle(&view, visual);
    assert_eq!(flow.borrow().next_deadline(), None);
    assert_eq!(
        view.read_with(visual, |view, cx| view.clock_text(cx)),
        "0.3 s"
    );
    advance(&view, visual, &clock, 699);
    settle(&view, visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.clock_text(cx)),
        "0.3 s"
    );
    advance(&view, visual, &clock, 1);
    settle(&view, visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.clock_text(cx)),
        "1.0 s"
    );
    advance(&view, visual, &clock, 1000);
    settle(&view, visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.clock_text(cx)),
        "2.0 s"
    );
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::Pause, cx);
    });
    settle(&view, visual);
    let paused = view.read_with(visual, |view, cx| view.clock_text(cx));
    assert_eq!(paused, "2.0 s");
    advance(&view, visual, &clock, 2000);
    settle(&view, visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.clock_text(cx)),
        paused
    );
}

#[gpui::test]
fn solution_uses_san_with_numbers_and_marks_the_played_part(cx: &mut TestAppContext) {
    let harness = Harness::new(
        cx,
        vec![fen_puzzle(
            "scholar",
            "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 3",
            "g8f6 h5f7",
            1200,
            &["mate"],
        )],
        true,
    );
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    let snapshot = flow.borrow().snapshot();
    let board = snapshot.board.as_ref().expect("board");
    assert_eq!(
        board.solution_san.as_slice(),
        &["3... Nf6".to_owned(), "4. Qxf7#".to_owned()]
    );
    let tokens = super::render_solution::solution_tokens(board);
    assert_eq!(
        tokens
            .iter()
            .map(|token| (token.text.as_str(), token.played))
            .collect::<Vec<_>>(),
        vec![("3... Nf6", true), ("4. Qxf7#", false)]
    );
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::SubmitMove("h5f7".into()), cx);
    });
    settle(&view, visual);
    let solved = flow.borrow().snapshot();
    let solved_board = solved.board.as_ref().expect("solved board");
    assert!(
        super::render_solution::solution_tokens(solved_board)
            .iter()
            .all(|token| token.played)
    );
    let tree = a11y(visual);
    assert!(tree.contains("Solution: 3... Nf6 4. Qxf7#"), "{tree}");
}

#[gpui::test]
fn solution_status_and_controls_stay_inside_every_window_size(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("long", "e2e4 e7e5 g1f3 b8c6")], true);
    let flow = Rc::clone(&harness.flow);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    view.update(visual, |view, cx| {
        view.dispatch(PuzzleAction::SubmitMove("e7e5".into()), cx);
        view.dispatch(PuzzleAction::SubmitMove("b8c6".into()), cx);
    });
    settle(&view, visual);
    assert_eq!(flow.borrow().snapshot().progress.solved, 1);
    assert!(visual.debug_bounds("solve-side-to-move").is_none());
    for (width, height) in [
        (1280.0, 800.0),
        (1000.0, 650.0),
        (640.0, 480.0),
        (420.0, 780.0),
    ] {
        resize(&view, visual, width, height);
        let window = visual
            .debug_bounds("solve-puzzles-view")
            .unwrap_or_else(|| panic!("view bounds at {width}x{height}"));
        for id in [
            "solve-result",
            "solve-solution-line",
            "solve-solution-controls",
        ] {
            let bounds = visual
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id} at {width}x{height}"));
            assert!(
                f32::from(bounds.origin.x) >= f32::from(window.origin.x),
                "{id} left at {width}x{height}: {bounds:?} in {window:?}"
            );
            assert!(
                f32::from(bounds.origin.y) >= f32::from(window.origin.y),
                "{id} top at {width}x{height}: {bounds:?} in {window:?}"
            );
            assert!(
                bounds.origin.x + bounds.size.width
                    <= window.origin.x + window.size.width + px(1.0),
                "{id} right at {width}x{height}: {bounds:?} in {window:?}"
            );
            assert!(
                bounds.origin.y + bounds.size.height
                    <= window.origin.y + window.size.height + px(1.0),
                "{id} bottom at {width}x{height}: {bounds:?} in {window:?}"
            );
        }
    }
}

#[gpui::test]
fn command_key_hints_live_in_tooltips_and_accessible_descriptions(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("p1", "e2e4 e7e5")], true);
    let (view, visual) = open_view(cx, &harness);
    let tree = a11y(visual);
    assert!(!tree.contains("Next puzzle (N)"), "{tree}");
    assert!(!tree.contains("Hint (H)"), "{tree}");
    let parsed: serde_json::Value = serde_json::from_str(&tree).expect("a11y json");
    let nodes = parsed
        .get("nodes")
        .and_then(|value| value.as_object())
        .expect("nodes");
    let mut next_description = None;
    let mut hint_description = None;
    for node in nodes.values() {
        let Some(aria) = node.get("aria") else {
            continue;
        };
        let label = aria.get("label").and_then(|value| value.as_str());
        let description = aria
            .get("description")
            .and_then(|value| value.as_str())
            .map(str::to_owned);
        match label {
            Some("Next puzzle") => next_description = description,
            Some("Hint") => hint_description = description,
            _ => {}
        }
    }
    assert_eq!(next_description.as_deref(), Some("N"));
    assert_eq!(hint_description.as_deref(), Some("H"));
    let bounds = visual.debug_bounds("solve-next").expect("next button");
    visual.simulate_mouse_move(bounds.center(), None, Modifiers::none());
    visual.executor().advance_clock(Duration::from_millis(500));
    settle(&view, visual);
    let hovered = a11y(visual);
    assert!(hovered.contains("\"role\": \"Tooltip\""), "{hovered}");
    assert!(hovered.contains("\"label\": \"N\""), "{hovered}");
}

#[gpui::test]
fn missing_snapshot_and_view_helpers_are_safe(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let flow = Rc::new(RefCell::new(SolvePuzzles::new(
        FakeDatabase::new(vec![]),
        Arc::new(FakeSessions::default()),
    )));
    let reader = Rc::clone(&flow);
    let writer = Rc::clone(&flow);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    let access = PuzzleAccess::new(
        move |_| Some(reader.borrow().snapshot()),
        {
            let clock = Rc::clone(&clock);
            move |_| clock.get()
        },
        move |_, action, now| {
            let mut guard = writer.borrow_mut();
            let effects = guard.apply(action, now);
            let open_game = pump_effects(&mut guard, effects, now).into_iter().next();
            Some(PuzzleUpdate {
                snapshot: guard.snapshot(),
                open_game,
            })
        },
    );
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = SolvePuzzlesView::new(access, cx);
        view.set_event_handler(|_, _| {});
        view
    });
    visual.simulate_accessibility_activation();
    visual.simulate_resize(size(px(1100.0), px(900.0)));
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.focus(window, cx);
            view.focus_board(window, cx);
            view.refresh_after_bounds(cx);
        });
    });
    settle(&view, visual);
    view.update(visual, |view, cx| {
        view.sync_filter_fields(cx);
        view.sync_board(cx);
        view.apply_filter_from_fields(cx);
    });
    let tree = a11y(visual);
    assert!(tree.contains("Open database"));
    let commands = view.read_with(visual, |view, _| view.commands(Language::German));
    assert!(
        commands
            .iter()
            .any(|command| command.id == super::CommandId::OpenDatabase && command.enabled)
    );
}

#[test]
fn every_current_lichess_theme_name_has_english_and_german_translations() {
    let themes = [
        "advancedPawn",
        "advantage",
        "anastasiaMate",
        "arabianMate",
        "attackingF2F7",
        "attraction",
        "backRankMate",
        "balestraMate",
        "blindSwineMate",
        "bishopEndgame",
        "bodenMate",
        "castling",
        "capturingDefender",
        "collinearMove",
        "cornerMate",
        "crushing",
        "discoveredCheck",
        "doubleBishopMate",
        "dovetailMate",
        "equality",
        "kingsideAttack",
        "clearance",
        "defensiveMove",
        "deflection",
        "discoveredAttack",
        "doubleCheck",
        "endgame",
        "enPassant",
        "epauletteMate",
        "exposedKing",
        "fork",
        "hangingPiece",
        "hookMate",
        "interference",
        "intermezzo",
        "killBoxMate",
        "pillsburysMate",
        "morphysMate",
        "swallowstailMate",
        "triangleMate",
        "vukovicMate",
        "knightEndgame",
        "long",
        "master",
        "masterVsMaster",
        "mate",
        "mateIn1",
        "mateIn2",
        "mateIn3",
        "mateIn4",
        "mateIn5",
        "middlegame",
        "oneMove",
        "opening",
        "operaMate",
        "pawnEndgame",
        "pin",
        "promotion",
        "queenEndgame",
        "queenRookEndgame",
        "queensideAttack",
        "quietMove",
        "rookEndgame",
        "sacrifice",
        "short",
        "skewer",
        "smotheredMate",
        "superGM",
        "trappedPiece",
        "underPromotion",
        "veryLong",
        "xRayAttack",
        "zugzwang",
        "mix",
        "playerGames",
    ];
    for theme in themes {
        for language in [Language::English, Language::German] {
            let translated = super::translate_themes::translated_theme(language, theme)
                .unwrap_or_else(|| panic!("missing translation for {theme}"));
            assert!(!translated.is_empty());
        }
    }
    assert_eq!(
        super::render_filter::theme_label(Language::German, "xRayAttack"),
        "Röntgenangriff"
    );
    assert_eq!(
        super::render_filter::theme_label(Language::German, "anastasiaMate"),
        "Anastasias Matt"
    );
    assert_eq!(
        super::render_filter::theme_label(Language::English, "custom_theme"),
        "Custom Theme"
    );
}

#[gpui::test]
fn hints_and_solution_leave_board_and_buttons_in_place(cx: &mut TestAppContext) {
    let harness = Harness::new(cx, vec![standard("p1", "e2e4 e7e5 g1f3 b8c6")], true);
    let clock = Rc::clone(&harness.clock);
    let (view, visual) = open_view(cx, &harness);
    advance(&view, visual, &clock, OPPONENT_ANIMATION_MS);
    settle(&view, visual);
    resize(&view, visual, 1280.0, 800.0);
    let places = |visual: &mut VisualTestContext| {
        ["puzzle-board", "enter-move-hit", "solve-next"]
            .map(|id| visual.debug_bounds(id).expect(id))
    };
    let before = places(visual);
    for command in ["solve-hint", "solve-hint", "solve-solution"] {
        click(visual, command);
        settle(&view, visual);
        assert_eq!(places(visual), before, "after {command}");
    }
    assert!(visual.debug_bounds("solve-solution-controls").is_some());
}
