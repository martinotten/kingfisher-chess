//! Puzzle activity wiring tests and their fake puzzle storage.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_channel::oneshot;
use futures_util::future::BoxFuture;
use gpui::{Modifiers, TestAppContext};
use kingfisher_app::arrange_tabs::{ActivityKind, TabContent, TabTitle};
use kingfisher_app::import_puzzles::{
    ImportEvent, ImportJob, ImportPuzzlesError, ImportPuzzlesPort, ImportRequest, ImportSummary,
    ImportUpdate, ListJob, PuzzleListPort, PuzzleSource,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleAnswer, NextPuzzleQuery, OpenedPuzzleDatabase, Puzzle,
    PuzzleDatabaseHandle, PuzzleDatabaseInfo, PuzzleDatabasePort, PuzzleId, PuzzleSessionPort,
    Rating, RatingRange, SolvePuzzlesError, ThemeCount,
};
use shakmaty::Square;

use super::super::start_environment::{ImportUpdates, PuzzleRuntime};
use super::*;
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation};

struct Inner {
    puzzles: Mutex<Vec<Puzzle>>,
    sessions: Mutex<BTreeMap<String, Vec<u8>>>,
    imports: Mutex<Vec<ImportRequest>>,
    /// The next import ends once this is answered.
    import_gate: Mutex<Option<oneshot::Receiver<()>>>,
    fail_write: AtomicBool,
}

#[derive(Clone)]
pub(super) struct FakePuzzles {
    inner: Arc<Inner>,
}

impl Default for FakePuzzles {
    fn default() -> Self {
        Self {
            inner: Arc::new(Inner {
                puzzles: Mutex::new(Vec::new()),
                sessions: Mutex::new(BTreeMap::new()),
                imports: Mutex::new(Vec::new()),
                import_gate: Mutex::new(None),
                fail_write: AtomicBool::new(false),
            }),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl FakePuzzles {
    pub(super) fn add_puzzle(&self, id: &str, moves: &str, rating: u16) {
        lock(&self.inner.puzzles).push(Puzzle {
            id: PuzzleId::new(id),
            fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".to_owned(),
            moves: moves.to_owned(),
            rating: Rating::new(rating),
            rating_deviation: 50,
            popularity: 80,
            nb_plays: 100,
            themes: vec!["mate".to_owned()],
        });
    }

    pub(super) fn set_fail_write(&self, value: bool) {
        self.inner.fail_write.store(value, Ordering::SeqCst);
    }

    pub(super) fn session_count(&self) -> usize {
        lock(&self.inner.sessions).len()
    }

    /// Keeps the next import running until the returned sender is used.
    fn hold_import(&self) -> oneshot::Sender<()> {
        let (end, gate) = oneshot::channel();
        *lock(&self.inner.import_gate) = Some(gate);
        end
    }

    pub(super) fn imports(&self) -> Vec<ImportRequest> {
        lock(&self.inner.imports).clone()
    }

    fn info(&self) -> PuzzleDatabaseInfo {
        let puzzles = lock(&self.inner.puzzles);
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for puzzle in puzzles.iter() {
            for theme in &puzzle.themes {
                *counts.entry(theme.clone()).or_default() += 1;
            }
        }
        let min = puzzles.iter().map(|p| p.rating).min();
        let max = puzzles.iter().map(|p| p.rating).max();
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

struct Handle {
    puzzles: Arc<Inner>,
}

impl PuzzleDatabaseHandle for Handle {
    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
        cancel: &Cancel,
    ) -> Result<NextPuzzleAnswer, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let puzzles = lock(&self.puzzles.puzzles);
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

impl PuzzleDatabasePort for FakePuzzles {
    fn open(
        &self,
        _database: &Path,
        cancel: &Cancel,
    ) -> Result<OpenedPuzzleDatabase, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        Ok(OpenedPuzzleDatabase {
            info: self.info(),
            handle: Arc::new(Handle {
                puzzles: Arc::clone(&self.inner),
            }),
        })
    }

    fn delete_database(&self, _database: &Path) -> Result<(), SolvePuzzlesError> {
        lock(&self.inner.puzzles).clear();
        Ok(())
    }
}

impl PuzzleSessionPort for FakePuzzles {
    fn read_session(&self, database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
        Ok(lock(&self.inner.sessions)
            .get(&database.display().to_string())
            .cloned())
    }

    fn quarantine_session(&self, database: &Path) -> Result<PathBuf, SolvePuzzlesError> {
        lock(&self.inner.sessions).remove(&database.display().to_string());
        Ok(database.with_extension("unreadable"))
    }

    fn write_session(&self, database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError> {
        if self.inner.fail_write.load(Ordering::SeqCst) {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        lock(&self.inner.sessions).insert(database.display().to_string(), bytes.to_vec());
        Ok(())
    }

    fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        lock(&self.inner.sessions).remove(&database.display().to_string());
        Ok(())
    }
}

impl ImportPuzzlesPort for FakePuzzles {
    fn import_puzzles(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError> {
        lock(&self.inner.imports).push(ImportRequest {
            source: PuzzleSource::File(job.source.to_path_buf()),
            target: job.target.to_path_buf(),
        });
        (job.on_event)(ImportEvent::Progress(
            kingfisher_app::import_puzzles::ImportProgress {
                bytes_read: 10,
                source_bytes: 10,
                puzzles: 1,
                invalid_lines: 0,
            },
        ));
        Ok(ImportSummary {
            bytes_read: 10,
            puzzles: 1,
            invalid_lines: 0,
        })
    }
}

impl PuzzleListPort for FakePuzzles {
    fn download(&self, _: ListJob) -> BoxFuture<'static, Result<(), ImportPuzzlesError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    fn discard(&self, _: &Path) {}
}

struct FakeImportUpdates {
    gate: Option<oneshot::Receiver<()>>,
    updates: VecDeque<ImportUpdate>,
}

impl ImportUpdates for FakeImportUpdates {
    fn next(&mut self) -> BoxFuture<'_, Option<ImportUpdate>> {
        Box::pin(async move {
            if let Some(gate) = self.gate.take() {
                let _ended = gate.await;
            }
            self.updates.pop_front()
        })
    }
}

impl PuzzleRuntime for FakePuzzles {
    fn begin_import(
        &self,
        _flow: &mut kingfisher_app::import_puzzles::ImportPuzzlesFlow,
        _job: u64,
        request: ImportRequest,
    ) -> Result<Box<dyn ImportUpdates>, ImportPuzzlesError> {
        lock(&self.inner.imports).push(request);
        Ok(Box::new(FakeImportUpdates {
            gate: lock(&self.inner.import_gate).take(),
            updates: VecDeque::from([
                ImportUpdate::Progress(kingfisher_app::import_puzzles::ImportProgress {
                    bytes_read: 10,
                    source_bytes: 10,
                    puzzles: 1,
                    invalid_lines: 0,
                }),
                ImportUpdate::Finished(Ok(ImportSummary {
                    bytes_read: 10,
                    puzzles: 1,
                    invalid_lines: 0,
                })),
            ]),
        }))
    }
}

fn open_puzzle_tab(visual: &mut VisualTestContext, harness: &Harness, path: &str) {
    draw(visual);
    click_debug(visual, "start-puzzles");
    settle(visual, harness);
    draw(visual);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from(path)])));
    click_debug(visual, "solve-open-database");
    pump_ui(visual);
    settle(visual, harness);
    draw(visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
}

fn click_puzzle_square(visual: &mut VisualTestContext, square: &str) {
    draw(visual);
    let board = visual.debug_bounds("enter-move-hit").expect("puzzle board");
    let geometry = BoardGeometry::new(f32::from(board.size.width), BoardOrientation::BlackBottom);
    let square: Square = square.parse().expect("square");
    let (x, y) = geometry.square_center(square).expect("square center");
    visual.simulate_click(
        gpui::point(board.origin.x + gpui::px(x), board.origin.y + gpui::px(y)),
        Modifiers::none(),
    );
    pump_ui(visual);
}

#[gpui::test]
async fn start_page_and_sidebar_pause_and_resume_a_puzzle_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-puzzles").is_some());
    click_debug(&mut visual, "start-puzzles");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("solve-puzzles-view").is_some());
    assert!(visual.debug_bounds("solve-no-database").is_some());
    assert!(visual.debug_bounds("sidebar-puzzles").is_some());
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        let tab = ws.tabs.active_tab().expect("puzzle tab");
        matches!(
            tab.content(),
            TabContent::Activity(ActivityKind::SolvePuzzles)
        ) && tab.title() == TabTitle::Activity(ActivityKind::SolvePuzzles)
    }));
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/tmp/ui-a.duckdb")])));
    click_debug(&mut visual, "solve-open-database");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    harness.clock.advance(Duration::from_millis(220));
    visual.executor().advance_clock(Duration::from_millis(220));
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.len()),
        1
    );
    harness.clock.advance(Duration::from_millis(3_000));
    visual
        .executor()
        .advance_clock(Duration::from_millis(3_000));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.puzzles.session_count(), 1);
    click_debug(&mut visual, "sidebar-puzzles");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    visual.simulate_keystrokes("ctrl-shift-u");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    harness.clock.advance(Duration::from_millis(300));
    visual.executor().advance_clock(Duration::from_millis(300));
    pump_ui(&mut visual);
    click_puzzle_square(&mut visual, "e7");
    click_puzzle_square(&mut visual, "e5");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("0.5 s") || tree.contains("0,5 s"),
        "paused solving clock kept running: {tree}"
    );
}

#[gpui::test]
async fn closing_a_puzzle_tab_waits_for_its_session_write(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-close.duckdb");
    let tab_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("puzzle tab")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    visual.run_until_parked();
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.tab(tab_id).is_none() && !ws.activities.contains_key(&tab_id)
    }));
    assert_eq!(harness.puzzles.session_count(), 1);
}

#[gpui::test]
async fn quitting_puzzle_tab_flushes_and_failed_save_asks_then_retries(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-quit.duckdb");
    harness.puzzles.set_fail_write(true);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("not be saved") || tree.contains("nicht gespeichert"),
        "{tree}"
    );
    assert_eq!(cx.windows().len(), 1);
    harness.puzzles.set_fail_write(false);
    click_debug(&mut visual, "dialog-choice-retry");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(harness.puzzles.session_count(), 1);
}

#[gpui::test]
async fn two_puzzle_tabs_stay_independent_and_analyse_opens_a_game_beside(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-one.duckdb");
    workspace_click(&handle, &mut visual, |ws, cx| ws.new_tab(cx));
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-two.duckdb");
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.len() == 2 && ws.activities.len() == 2
    }));
    draw(&mut visual);
    click_debug(&mut visual, "solve-analyse");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        let active = ws.tabs.active_tab().expect("game tab");
        matches!(active.content(), TabContent::Game(_))
    }));
}

#[gpui::test]
async fn closing_a_puzzle_tab_drops_its_pending_open_job(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-puzzles");
    settle(&mut visual, &harness);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/tmp/ui-stale.duckdb")])));
    click_debug(&mut visual, "solve-open-database");
    pump_ui(&mut visual);
    let tab_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("puzzle tab")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    visual.run_until_parked();
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.tab(tab_id).is_none()
    }));
    assert_eq!(harness.puzzles.session_count(), 0);
}

#[gpui::test]
async fn a_restarted_window_reopens_the_last_puzzle_database(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-last.duckdb");
    visual.simulate_close();
    settle(&mut visual, &harness);
    visual.run_until_parked();
    let restarted = harness.restarted();
    let (_handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    assert!(workspace_click(&_handle, &mut visual, |ws, _| {
        ws.tabs.active_tab().is_some_and(|tab| {
            matches!(
                tab.content(),
                TabContent::Activity(ActivityKind::SolvePuzzles)
            )
        })
    }));
}

#[gpui::test]
async fn import_is_a_screen_of_the_puzzle_tab_and_opens_the_new_database(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-puzzles");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "solve-import");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("import-puzzles-view").is_some());
    assert!(visual.debug_bounds("solve-puzzles-view").is_none());
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.len()),
        1
    );
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/tmp/list.csv")])));
    harness
        .prompts
        .push_new_path(Ok(Some(PathBuf::from("/tmp/imported.duckdb"))));
    click_debug(&mut visual, "import-choose-source");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "import-choose-target");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "import-start");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("import-solve").is_some());
    assert_eq!(harness.puzzles.imports().len(), 1);
    click_debug(&mut visual, "import-solve");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.len() == 1
            && ws.tabs.active_tab().is_some_and(|tab| {
                matches!(
                    tab.content(),
                    TabContent::Activity(ActivityKind::SolvePuzzles)
                )
            })
    }));
}

#[gpui::test]
async fn a_database_open_in_another_tab_is_shown_there_instead(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-shared.duckdb");
    let first = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active());
    workspace_click(&handle, &mut visual, |ws, cx| ws.new_tab(cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-puzzles");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("solve-no-database").is_some());
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/tmp/ui-shared.duckdb")])));
    click_debug(&mut visual, "solve-open-database");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    let active = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active());
    assert_eq!(active, first);
}

#[gpui::test]
async fn choosing_the_open_database_again_keeps_its_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-again.duckdb");
    let first = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active());
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/tmp/ui-again.duckdb")])));
    click_debug(&mut visual, "solve-open-database");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    let active = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active());
    assert_eq!(active, first);
}

#[gpui::test]
async fn results_lost_while_closing_the_tab_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-lost.duckdb");
    harness.puzzles.set_fail_write(true);
    workspace_click(&handle, &mut visual, |ws, cx| {
        let tab = ws.tabs.active().expect("puzzle tab");
        ws.request_close_tab(tab, Some(tab), cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(tree.contains("ui-lost.duckdb"), "{tree}");
}

#[gpui::test]
async fn an_open_tab_can_change_to_another_database(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-first.duckdb");
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/tmp/ui-second.duckdb")])));
    click_debug(&mut visual, "solve-open-database");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("ui-second.duckdb"), "{tree}");
    click_debug(&mut visual, "solve-import");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("import-puzzles-view").is_some());
}

#[gpui::test]
async fn puzzles_of_lichess_are_downloaded_into_the_chosen_file(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-puzzles");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "solve-import");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.prompts.push_new_path(Ok(None));
    click_debug(&mut visual, "import-download");
    settle(&mut visual, &harness);
    assert!(harness.puzzles.imports().is_empty());

    let target = PathBuf::from("/tmp/lichess.duckdb");
    harness.prompts.push_new_path(Ok(Some(target.clone())));
    click_debug(&mut visual, "import-download");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let source = PuzzleSource::Lichess;
    assert_eq!(
        harness.puzzles.imports(),
        [ImportRequest { source, target }]
    );
    click_debug(&mut visual, "import-solve");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("puzzle-board").is_some());
}

#[gpui::test]
async fn puzzles_go_on_while_new_ones_arrive_and_are_not_taken_away(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.puzzles.add_puzzle("p1", "e2e4 e7e5", 1200);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_puzzle_tab(&mut visual, &harness, "/tmp/ui-current.duckdb");
    let show = |visual: &mut VisualTestContext, id| {
        click_debug(visual, id);
        settle(visual, &harness);
        draw(visual);
    };
    show(&mut visual, "solve-import");
    show(&mut visual, "import-back");
    assert!(a11y(&mut visual).contains("ui-current.duckdb"));

    show(&mut visual, "solve-import");
    let end = harness.puzzles.hold_import();
    let target = PathBuf::from("/tmp/ui-arriving.duckdb");
    harness.prompts.push_new_path(Ok(Some(target)));
    show(&mut visual, "import-download");
    show(&mut visual, "import-back");
    end.send(()).expect("the import runs");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("ui-current.duckdb"));

    show(&mut visual, "solve-import");
    assert!(visual.debug_bounds("import-back").is_none());
    show(&mut visual, "import-solve");
    assert!(a11y(&mut visual).contains("ui-arriving.duckdb"));
}
