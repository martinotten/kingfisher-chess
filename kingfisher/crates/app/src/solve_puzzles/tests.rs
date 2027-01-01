//! Tests of the puzzle solving state machine, requests and session writer.

#![allow(
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::too_many_lines,
    reason = "behaviour tests follow complete multi-step flows"
)]

mod open_session;
mod remember_session;
mod request_next;
mod solve_puzzle;
mod store_settings;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kingfisher_domain::solve_puzzles::PuzzleLine;
use shakmaty::Position;

use crate::remember_choice::{ChoiceStore, MemoryStore, StoreError};
use crate::run_jobs::Cancel;

use super::*;

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

struct FakeState {
    puzzles: Mutex<Vec<(Puzzle, Vec<String>)>>,
    queries: Mutex<Vec<(PuzzleFilter, u64, u64)>>,
    opens: AtomicUsize,
    alive: AtomicUsize,
    next_error: Mutex<Option<SolvePuzzlesError>>,
    open_error: Mutex<Option<SolvePuzzlesError>>,
    delete_error: Mutex<Option<SolvePuzzlesError>>,
    deleted: Mutex<Vec<PathBuf>>,
}

struct FakeDatabase {
    state: Arc<FakeState>,
}

struct FakeHandle {
    state: Arc<FakeState>,
}

impl Drop for FakeHandle {
    fn drop(&mut self) {
        self.state.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl FakeDatabase {
    fn new(items: Vec<(Puzzle, Vec<String>)>) -> Arc<Self> {
        Arc::new(Self {
            state: Arc::new(FakeState {
                puzzles: Mutex::new(items),
                queries: Mutex::new(Vec::new()),
                opens: AtomicUsize::new(0),
                alive: AtomicUsize::new(0),
                next_error: Mutex::new(None),
                open_error: Mutex::new(None),
                delete_error: Mutex::new(None),
                deleted: Mutex::new(Vec::new()),
            }),
        })
    }

    fn set_next_error(&self, error: Option<SolvePuzzlesError>) {
        *self.state.next_error.lock().unwrap() = error;
    }

    fn set_open_error(&self, error: Option<SolvePuzzlesError>) {
        *self.state.open_error.lock().unwrap() = error;
    }

    fn set_delete_error(&self, error: Option<SolvePuzzlesError>) {
        *self.state.delete_error.lock().unwrap() = error;
    }

    fn queries(&self) -> Vec<(PuzzleFilter, u64, u64)> {
        self.state.queries.lock().unwrap().clone()
    }

    fn opens(&self) -> usize {
        self.state.opens.load(Ordering::SeqCst)
    }

    fn alive(&self) -> usize {
        self.state.alive.load(Ordering::SeqCst)
    }

    fn delete_calls(&self) -> usize {
        self.state.deleted.lock().unwrap().len()
    }
}

impl PuzzleDatabasePort for FakeDatabase {
    fn open(
        &self,
        _database: &Path,
        cancel: &Cancel,
    ) -> Result<OpenedPuzzleDatabase, SolvePuzzlesError> {
        self.state.opens.fetch_add(1, Ordering::SeqCst);
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        if let Some(error) = self.state.open_error.lock().unwrap().clone() {
            return Err(error);
        }
        self.state.alive.fetch_add(1, Ordering::SeqCst);
        let info = self.info();
        Ok(OpenedPuzzleDatabase {
            info,
            handle: Arc::new(FakeHandle {
                state: Arc::clone(&self.state),
            }),
        })
    }

    fn delete_database(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        if let Some(error) = self.state.delete_error.lock().unwrap().clone() {
            return Err(error);
        }
        self.state
            .deleted
            .lock()
            .unwrap()
            .push(database.to_path_buf());
        self.state.puzzles.lock().unwrap().clear();
        Ok(())
    }
}

impl FakeDatabase {
    fn info(&self) -> PuzzleDatabaseInfo {
        let puzzles = self.state.puzzles.lock().unwrap();
        let count = puzzles.len() as u64;
        let min = puzzles.iter().map(|item| item.0.rating).min();
        let max = puzzles.iter().map(|item| item.0.rating).max();
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for (_, themes) in puzzles.iter() {
            for theme in themes {
                *counts.entry(theme.clone()).or_insert(0) += 1;
            }
        }
        PuzzleDatabaseInfo {
            puzzle_count: count,
            rating_range: min.zip(max).map(|(min, max)| RatingRange { min, max }),
            themes: counts
                .into_iter()
                .map(|(name, count)| ThemeCount { name, count })
                .collect(),
        }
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
        self.state
            .queries
            .lock()
            .unwrap()
            .push((query.filter.clone(), query.seed, query.cursor));
        if let Some(error) = self.state.next_error.lock().unwrap().clone() {
            return Err(error);
        }
        let puzzles = self.state.puzzles.lock().unwrap();
        let matching: Vec<&(Puzzle, Vec<String>)> = puzzles
            .iter()
            .filter(|(puzzle, themes)| {
                let rating = puzzle.rating.value();
                rating >= query.filter.range.min.value()
                    && rating <= query.filter.range.max.value()
                    && query
                        .filter
                        .themes
                        .iter()
                        .all(|wanted| themes.iter().any(|theme| theme == wanted))
            })
            .collect();
        let count = matching.len() as u64;
        if query.cursor >= count {
            return Ok(NextPuzzleAnswer::Exhausted { match_count: count });
        }
        let Some(item) = matching.get(query.cursor as usize) else {
            return Ok(NextPuzzleAnswer::Exhausted { match_count: count });
        };
        Ok(NextPuzzleAnswer::Puzzle(NextPuzzle {
            puzzle: item.0.clone(),
            next_cursor: query.cursor.saturating_add(1),
        }))
    }
}

#[derive(Default)]
struct FakeSessions {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    backups: Mutex<Vec<PathBuf>>,
    writes: AtomicUsize,
    fail_write: Mutex<bool>,
    fail_read: Mutex<bool>,
    fail_quarantine: Mutex<bool>,
}

impl FakeSessions {
    fn key(database: &Path) -> String {
        database.to_string_lossy().into_owned()
    }

    fn put(&self, database: &Path, bytes: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(Self::key(database), bytes.to_vec());
    }

    fn get(&self, database: &Path) -> Option<Vec<u8>> {
        self.files
            .lock()
            .unwrap()
            .get(&Self::key(database))
            .cloned()
    }

    fn write_count(&self) -> usize {
        self.writes.load(Ordering::SeqCst)
    }
}

impl PuzzleSessionPort for FakeSessions {
    fn read_session(&self, database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
        if *self.fail_read.lock().unwrap() {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        Ok(self.get(database))
    }

    fn quarantine_session(&self, database: &Path) -> Result<PathBuf, SolvePuzzlesError> {
        if *self.fail_quarantine.lock().unwrap() {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        self.files.lock().unwrap().remove(&Self::key(database));
        let backup = PathBuf::from(format!("/profile/{}.unreadable", database.display()));
        self.backups.lock().unwrap().push(backup.clone());
        Ok(backup)
    }

    fn write_session(&self, database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if *self.fail_write.lock().unwrap() {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        self.put(database, bytes);
        Ok(())
    }

    fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        self.files.lock().unwrap().remove(&Self::key(database));
        Ok(())
    }
}

fn puzzle(id: &str, fen: &str, moves: &str, rating: u16) -> Puzzle {
    Puzzle {
        id: PuzzleId::new(id),
        fen: fen.to_owned(),
        moves: moves.to_owned(),
        rating: Rating::new(rating),
        rating_deviation: 50,
        popularity: 80,
        nb_plays: 100,
        themes: Vec::new(),
    }
}

fn standard(id: &str, moves: &str, rating: u16) -> Puzzle {
    puzzle(id, START_FEN, moves, rating)
}

fn setup(
    items: Vec<(Puzzle, Vec<String>)>,
) -> (SolvePuzzles, Arc<FakeDatabase>, Arc<FakeSessions>) {
    let database = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let flow = SolvePuzzles::new(database.clone(), sessions.clone());
    (flow, database, sessions)
}

fn open_flow(flow: &mut SolvePuzzles, path: &str, seed: u64) -> Result<(), SolvePuzzlesError> {
    let request = flow.request_open(Path::new(path), seed);
    let result = request.run(&Cancel::new());
    flow.apply_open_result(result)
}

fn fetch_next(flow: &mut SolvePuzzles, now: Duration) -> Result<Option<Puzzle>, SolvePuzzlesError> {
    let request = flow.request_next()?;
    let result = request.run(&Cancel::new());
    let applied = flow.apply_next_result(result, now)?;
    Ok(matches!(applied, NextPuzzleApplication::Started).then(|| flow.current().unwrap().clone()))
}

fn drive_effects(
    flow: &mut SolvePuzzles,
    effects: Vec<PuzzleEffect>,
    now: Duration,
) -> Vec<PuzzleEffect> {
    let mut queue: std::collections::VecDeque<PuzzleEffect> = effects.into();
    let mut left = Vec::new();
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
            PuzzleEffect::OpenGame { .. } => left.push(effect),
        }
    }
    left
}

fn start_tab(flow: &mut SolvePuzzles, path: &str, now: Duration) -> Vec<PuzzleEffect> {
    let effects = flow.apply(PuzzleAction::OpenDatabase(PathBuf::from(path)), now);
    drive_effects(flow, effects, now)
}

fn next_tab(flow: &mut SolvePuzzles, now: Duration) -> Vec<PuzzleEffect> {
    let effects = flow.apply(PuzzleAction::Next, now);
    drive_effects(flow, effects, now)
}

trait Tap: Sized {
    fn tap(self, f: impl FnOnce(&mut Self)) -> Self;
}

impl<T> Tap for T {
    fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

fn db2(items: Vec<(Puzzle, Vec<String>)>) -> Arc<FakeDatabase> {
    FakeDatabase::new(items)
}

impl PuzzleFilter {
    pub(crate) fn with_themes(mut self, themes: Vec<String>) -> Self {
        self.themes = themes;
        self
    }
}
