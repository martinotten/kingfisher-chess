#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "flow tests walk complete sessions, colour opens and ordered save sequences"
)]
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use shakmaty::san::San;
use shakmaty::{Chess, Color, Move, Position, Square};

use super::*;
use crate::practice_openings::{
    CardView, CoverageReport, DailyNewCount, Hint, HintLevel, OpenedRepertoire, PlayedMove,
    PositionKey, PracticeError, PracticeNotice, PracticeStore, PracticeTime, ProgressLoad,
    RepertoireRef, Timestamp,
};

const PGN: &str = "1. e4 e5 2. Nf3 Nc6 *";
const ONE_CARD: &str = "1. e4 *";
const DAY: i64 = 24 * 60 * 60 * 1000;

fn at(millis: i64) -> PracticeTime {
    PracticeTime::utc(Timestamp(millis))
}

struct TestStore {
    pgn: String,
    loaded: Mutex<ColourProgress>,
    saved: Mutex<Vec<(Color, RepertoireProgress)>>,
    failures: AtomicUsize,
    always_fail: std::sync::atomic::AtomicBool,
    read_failures: AtomicUsize,
    notice: Option<PracticeNotice>,
}

#[derive(Default)]
struct ColourProgress {
    white: RepertoireProgress,
    black: RepertoireProgress,
}

impl ColourProgress {
    fn get(&self, color: Color) -> &RepertoireProgress {
        match color {
            Color::White => &self.white,
            Color::Black => &self.black,
        }
    }

    fn set(&mut self, color: Color, progress: RepertoireProgress) {
        match color {
            Color::White => self.white = progress,
            Color::Black => self.black = progress,
        }
    }
}

impl TestStore {
    fn new(pgn: &str) -> Self {
        Self {
            pgn: pgn.to_owned(),
            loaded: Mutex::new(ColourProgress::default()),
            saved: Mutex::new(Vec::new()),
            failures: AtomicUsize::new(0),
            always_fail: std::sync::atomic::AtomicBool::new(false),
            read_failures: AtomicUsize::new(0),
            notice: None,
        }
    }

    fn fail_next(&self) {
        self.failures.store(1, Ordering::SeqCst);
    }

    fn fail_always(&self) {
        self.always_fail.store(true, Ordering::SeqCst);
    }

    fn fail_next_read(&self) {
        self.read_failures.store(1, Ordering::SeqCst);
    }

    fn writes(&self) -> usize {
        self.saved.lock().unwrap().len()
    }

    fn saved_colours(&self) -> Vec<Color> {
        self.saved
            .lock()
            .unwrap()
            .iter()
            .map(|(color, _)| *color)
            .collect()
    }
}

impl PracticeStore for TestStore {
    fn read_repertoire(&self, path: &Path) -> Result<String, PracticeError> {
        let failures = self.read_failures.load(Ordering::SeqCst);
        if failures > 0 {
            self.read_failures.store(failures - 1, Ordering::SeqCst);
            return Err(PracticeError::Read {
                path: path.to_path_buf(),
                source: io::Error::other("unreadable"),
            });
        }
        Ok(self.pgn.clone())
    }

    fn load_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        _keys: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        Ok(ProgressLoad {
            progress: self.loaded.lock().unwrap().get(repertoire.color).clone(),
            notice: self.notice.clone(),
        })
    }

    fn save_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        let failures = self.failures.load(Ordering::SeqCst);
        if self.always_fail.load(Ordering::SeqCst) || failures > 0 {
            if failures > 0 {
                self.failures.store(failures - 1, Ordering::SeqCst);
            }
            return Err(PracticeError::Write {
                path: repertoire.path.to_path_buf(),
                source: io::Error::other("disk full"),
            });
        }
        self.saved
            .lock()
            .unwrap()
            .push((repertoire.color, progress.clone()));
        self.loaded
            .lock()
            .unwrap()
            .set(repertoire.color, progress.clone());
        Ok(())
    }
}

fn open_flow_at(store: &TestStore, color: Color, time: PracticeTime) -> PracticeFlow {
    let opened = OpenedRepertoire::open(Path::new("/games/rep.pgn"), color, store, time)
        .expect("repertoire opens");
    PracticeFlow::new(opened, "rep.pgn", time)
}

fn open_flow(store: &TestStore, color: Color) -> PracticeFlow {
    open_flow_at(store, color, at(0))
}

fn snapshot(flow: &mut PracticeFlow) -> PracticeViewState {
    flow.snapshot(at(0))
}

fn training(flow: &mut PracticeFlow) -> PracticeTraining {
    match snapshot(flow).screen {
        PracticeScreen::Training(training) => *training,
        other => panic!("expected training, got {other:?}"),
    }
}

fn card(flow: &mut PracticeFlow) -> CardView {
    training(flow).card.expect("card")
}

fn after_e4_e5() -> Chess {
    let mut position = Chess::default();
    for san in ["e4", "e5"] {
        let next = position
            .clone()
            .play(played(&position, san))
            .expect("legal move");
        position = next;
    }
    position
}

fn played(position: &Chess, san: &str) -> Move {
    let parsed: San = san.parse().expect("san");
    parsed.to_move(position).expect("legal move")
}

fn answer_at(flow: &mut PracticeFlow, san: &str, time: PracticeTime) {
    let position = card(flow).position;
    let mv = played(&position, san);
    flow.apply(PracticeAction::Answer(mv), time)
        .expect("answer recorded");
}

fn answer(flow: &mut PracticeFlow, san: &str) {
    answer_at(flow, san, at(0));
}

#[test]
fn overview_session_and_position_context_show_line_last_move_and_turn() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    let overview = snapshot(&mut flow);
    assert!(matches!(overview.screen, PracticeScreen::Overview));
    assert_eq!(overview.repertoire_name, "rep.pgn");
    assert_eq!(overview.color, Color::White);
    assert_eq!(overview.mode, SessionMode::SinglePositions);
    assert_eq!(overview.stats.total, 2);
    assert_eq!(overview.stats.new_available, 2);
    assert!(matches!(overview.save, PracticeSaveState::Idle));
    assert_eq!(overview.notice, None);
    assert!(overview.open_error.is_none());

    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    let first = card(&mut flow);
    assert!(first.line.is_empty());
    assert_eq!(first.last_move, None);
    assert_eq!(first.position.turn(), Color::White);
    assert_eq!(training(&mut flow).totals.remaining, 2);
    assert!(training(&mut flow).hint.is_none());
    assert!(training(&mut flow).feedback.is_none());

    answer(&mut flow, "e4");
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    let second = card(&mut flow);
    assert_eq!(second.position.turn(), Color::White);
    assert_eq!(second.line, vec!["e4".to_owned(), "e5".to_owned()]);
    assert_eq!(second.last_move, Some((Square::E7, Square::E5)));
    assert_eq!(training(&mut flow).totals.correct, 1);
    assert_eq!(training(&mut flow).totals.remaining, 1);

    flow.apply(PracticeAction::BackToOverview, at(0)).unwrap();
    assert!(matches!(
        snapshot(&mut flow).screen,
        PracticeScreen::Overview
    ));
    flow.apply(PracticeAction::SetMode(SessionMode::WholeLines), at(0))
        .unwrap();
    assert_eq!(snapshot(&mut flow).mode, SessionMode::WholeLines);

    let black_store = TestStore::new(PGN);
    let mut black = open_flow(&black_store, Color::Black);
    black.apply(PracticeAction::StartSession, at(0)).unwrap();
    let first = card(&mut black);
    assert_eq!(first.position.turn(), Color::Black);
    assert_eq!(first.line, vec!["e4".to_owned()]);
    assert_eq!(first.last_move, Some((Square::E2, Square::E4)));
}

#[test]
fn hints_walk_three_levels_and_reset_on_next_card() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    flow.apply(PracticeAction::RevealHint, at(0)).unwrap();
    let state = training(&mut flow);
    assert_eq!(state.hint_level, Some(HintLevel::One));
    assert!(matches!(state.hint, Some(Hint::Piece { .. })));
    assert_eq!(state.totals.hint_level, Some(HintLevel::One));
    flow.apply(PracticeAction::RevealHint, at(0)).unwrap();
    let state = training(&mut flow);
    assert_eq!(state.hint_level, Some(HintLevel::Two));
    assert!(matches!(state.hint, Some(Hint::Squares { .. })));
    flow.apply(PracticeAction::RevealHint, at(0)).unwrap();
    let state = training(&mut flow);
    assert_eq!(state.hint_level, Some(HintLevel::Three));
    assert_eq!(
        state.hint,
        Some(Hint::Answer {
            moves: vec![crate::practice_openings::ExpectedMove {
                chess_move: played(&Chess::default(), "e4"),
                san: "e4".to_owned(),
            }],
        })
    );
    flow.apply(PracticeAction::RevealHint, at(0)).unwrap();
    assert_eq!(training(&mut flow).hint_level, Some(HintLevel::Three));
}

#[test]
fn wrong_answer_reveals_solution_on_request_without_changing_grade() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "d4");
    let state = training(&mut flow);
    assert_eq!(
        state.feedback,
        Some(PracticeFeedback::Wrong {
            played: Some("d4".to_owned()),
            answer: None,
        })
    );
    assert_eq!(state.totals.wrong, 1);
    assert_eq!(state.totals.correct, 0);
    let progress_before = flow.progress().clone();
    let save_before = matches!(snapshot(&mut flow).save, PracticeSaveState::Saving);
    flow.apply(PracticeAction::ShowAnswer, at(0)).unwrap();
    let state = training(&mut flow);
    assert_eq!(
        state.feedback,
        Some(PracticeFeedback::Wrong {
            played: Some("d4".to_owned()),
            answer: Some(vec!["e4".to_owned()]),
        })
    );
    assert_eq!(state.totals.wrong, 1);
    assert_eq!(state.totals.correct, 0);
    assert_eq!(flow.progress(), &progress_before);
    assert!(save_before);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));

    flow.apply(PracticeAction::ShowAnswer, at(0)).unwrap();
    assert_eq!(
        training(&mut flow).feedback,
        Some(PracticeFeedback::Wrong {
            played: Some("d4".to_owned()),
            answer: Some(vec!["e4".to_owned()]),
        })
    );
}

#[test]
fn showing_answer_before_answering_grades_again_and_asks_again() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    let first = card(&mut flow).key;
    assert!(!flow.has_unsaved());
    flow.apply(PracticeAction::ShowAnswer, at(0)).unwrap();
    let state = training(&mut flow);
    assert_eq!(
        state.feedback,
        Some(PracticeFeedback::AnswerShown {
            moves: vec!["e4".to_owned()],
        })
    );
    assert_eq!(state.totals.wrong, 1);
    assert_eq!(state.totals.correct, 0);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));
    assert!(flow.has_unsaved());
    let stored = flow.progress().card(&first).expect("first card progress");
    assert_eq!(stored.mistakes, 1);
    assert_eq!(stored.reviews, 1);

    flow.apply(PracticeAction::ShowAnswer, at(0)).unwrap();
    assert_eq!(
        training(&mut flow).feedback,
        Some(PracticeFeedback::AnswerShown {
            moves: vec!["e4".to_owned()],
        })
    );
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    let second = card(&mut flow);
    assert_ne!(second.key, first);
    assert_eq!(second.line, vec!["e4".to_owned(), "e5".to_owned()]);
    assert_eq!(training(&mut flow).totals.correct, 0);
    assert_eq!(training(&mut flow).totals.wrong, 1);

    answer(&mut flow, "Nf3");
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    let repeated = card(&mut flow);
    assert_eq!(repeated.key, first);
    answer(&mut flow, "e4");
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    assert!(matches!(
        snapshot(&mut flow).screen,
        PracticeScreen::Result(_)
    ));
    let stored = flow.progress().card(&first).expect("first card progress");
    assert_eq!(stored.mistakes, 1);
    assert_eq!(stored.reviews, 2);
}

#[test]
fn correct_answers_follow_whole_lines_and_finish_in_result() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::SetMode(SessionMode::WholeLines), at(0))
        .unwrap();
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    let state = training(&mut flow);
    assert_eq!(
        state.feedback,
        Some(PracticeFeedback::Correct {
            played: Some("e4".to_owned()),
            opponent: Some("e5".to_owned()),
        })
    );
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    assert!(training(&mut flow).feedback.is_none());
    assert_eq!(training(&mut flow).totals.correct, 1);
    answer(&mut flow, "Nf3");
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    match snapshot(&mut flow).screen {
        PracticeScreen::Result(result) => {
            assert_eq!(result.totals.correct, 2);
            assert_eq!(result.totals.remaining, 0);
            assert_eq!(result.stats.total, 2);
        }
        other => panic!("expected result, got {other:?}"),
    }

    let mut transcript = snapshot(&mut flow).screen;
    assert!(matches!(transcript, PracticeScreen::Result(_)));
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    transcript = snapshot(&mut flow).screen;
    assert!(matches!(transcript, PracticeScreen::Result(_)));
}

#[test]
fn save_requests_rise_in_order_and_stale_results_are_ignored() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    assert!(flow.take_save_request().is_none());
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));
    assert!(flow.has_unsaved());
    let first = flow.take_save_request().expect("first save request");
    assert_eq!(first.order(), 1);
    assert!(flow.take_save_request().is_none());
    let first_result = first.run(&store);
    assert_eq!(first_result.order(), 1);
    flow.take_save_result(first_result.clone());
    assert!(matches!(snapshot(&mut flow).save, PracticeSaveState::Saved));
    assert!(!flow.has_unsaved());
    assert_eq!(store.writes(), 1);

    flow.apply(PracticeAction::Next, at(0)).unwrap();
    answer(&mut flow, "Nf3");
    let second = flow.take_save_request().expect("second save request");
    assert_eq!(second.order(), 2);
    flow.take_save_result(first_result);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));
    let expected = second.progress().clone();
    let second_result = second.run(&store);
    assert_eq!(second_result.order(), 2);
    flow.take_save_result(second_result);
    assert!(matches!(snapshot(&mut flow).save, PracticeSaveState::Saved));
    assert!(!flow.has_unsaved());
    assert_eq!(store.writes(), 2);
    assert_eq!(flow.progress(), &expected);

    let extra_store = TestStore::new(PGN);
    let mut extra = open_flow(&extra_store, Color::White);
    extra.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut extra, "e4");
    let request = extra.take_save_request().unwrap();
    let result = request.run(&extra_store);
    extra.take_save_result(result.clone());
    assert!(matches!(
        snapshot(&mut extra).save,
        PracticeSaveState::Saved
    ));
    extra.take_save_result(result);
    assert!(matches!(
        snapshot(&mut extra).save,
        PracticeSaveState::Saved
    ));
}

#[test]
fn save_result_requires_matching_order_and_version_individually() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    let request = flow.take_save_request().expect("save request");
    let result = request.run(&store);
    let mut wrong_order = result.clone();
    wrong_order.order += 1;
    flow.take_save_result(wrong_order);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));
    assert!(flow.has_unsaved());
    let mut wrong_version = result.clone();
    wrong_version.version += 1;
    flow.take_save_result(wrong_version);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));
    assert!(flow.has_unsaved());
    flow.take_save_result(result);
    assert!(matches!(snapshot(&mut flow).save, PracticeSaveState::Saved));
    assert!(!flow.has_unsaved());
}

#[test]
fn progress_changed_during_a_save_keeps_saving_and_writes_latest_next() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    let first = flow.take_save_request().unwrap();
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    answer(&mut flow, "Nf3");
    assert!(flow.take_save_request().is_none());
    let first_result = first.run(&store);
    flow.take_save_result(first_result);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));
    assert!(flow.has_unsaved());
    let second = flow.take_save_request().expect("newer save request");
    assert_eq!(second.order(), 2);
    let expected = second.progress().clone();
    let second_result = second.run(&store);
    flow.take_save_result(second_result);
    assert!(matches!(snapshot(&mut flow).save, PracticeSaveState::Saved));
    assert!(!flow.has_unsaved());
    assert_eq!(store.writes(), 2);
    assert_eq!(flow.progress(), &expected);
}

#[test]
fn pumping_requests_after_failure_stops_after_one_write() {
    let store = TestStore::new(PGN);
    store.fail_always();
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    let mut writes = 0;
    while let Some(request) = flow.take_save_request() {
        writes += 1;
        assert!(writes <= 1, "save route looped after a failed write");
        let result = request.run(&store);
        flow.take_save_result(result);
    }
    assert_eq!(writes, 1);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Failed(_)
    ));
    assert!(flow.has_unsaved());
    assert!(flow.take_save_request().is_none());
}

#[test]
fn retry_new_progress_and_closing_attempt_reopen_saves_after_failure() {
    let store = TestStore::new(PGN);
    store.fail_always();
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    let first = flow.take_save_request().unwrap();
    let failed = first.run(&store);
    flow.take_save_result(failed);
    assert!(flow.take_save_request().is_none());

    flow.apply(PracticeAction::RetrySave, at(0)).unwrap();
    let retry = flow.take_save_request().expect("explicit retry request");
    assert_eq!(retry.order(), 2);
    let failed = retry.run(&store);
    flow.take_save_result(failed);
    assert!(flow.take_save_request().is_none());

    flow.apply(PracticeAction::Next, at(0)).unwrap();
    answer(&mut flow, "Nf3");
    let newer = flow.take_save_request().expect("new progress saves");
    assert_eq!(newer.order(), 3);
    let failed = newer.run(&store);
    flow.take_save_result(failed);
    assert!(flow.take_save_request().is_none());

    let closing = flow
        .take_closing_save_request()
        .expect("closing attempt after failure");
    assert_eq!(closing.order(), 4);
    let failed = closing.run(&store);
    flow.take_save_result(failed);
    assert!(flow.has_unsaved());
}

#[test]
fn closing_attempt_writes_unsaved_progress_after_failed_save() {
    let store = TestStore::new(PGN);
    store.fail_next();
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    let first = flow.take_save_request().unwrap();
    let failed = first.run(&store);
    flow.take_save_result(failed);
    assert!(flow.take_save_request().is_none());
    let closing = flow.take_closing_save_request().expect("closing attempt");
    assert_eq!(closing.order(), 2);
    let result = closing.run(&store);
    flow.take_save_result(result);
    assert!(matches!(snapshot(&mut flow).save, PracticeSaveState::Saved));
    assert!(!flow.has_unsaved());
}

#[test]
fn failed_save_new_progress_supersedes_the_old_request() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    let first = flow.take_save_request().unwrap();
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    answer(&mut flow, "Nf3");
    let first_result = first.run(&store);
    flow.take_save_result(first_result);
    assert!(matches!(
        snapshot(&mut flow).save,
        PracticeSaveState::Saving
    ));
    assert!(flow.has_unsaved());
    let second = flow.take_save_request().unwrap();
    assert_eq!(second.order(), 2);
    let expected = second.progress().clone();
    let second_result = second.run(&store);
    flow.take_save_result(second_result);
    assert!(matches!(snapshot(&mut flow).save, PracticeSaveState::Saved));
    assert_eq!(store.writes(), 2);
    assert_eq!(flow.progress(), &expected);
}

#[test]
fn time_comes_from_the_caller_after_midnight() {
    let store = TestStore::new(PGN);
    let open_time = at(23 * 3_600_000 + 50 * 60_000);
    let answer_time = at(DAY + 10 * 60_000);
    let mut flow = open_flow_at(&store, Color::White, open_time);
    flow.apply(PracticeAction::StartSession, open_time).unwrap();
    let first = card(&mut flow).key;
    answer_at(&mut flow, "e4", answer_time);
    let view = flow.snapshot(answer_time);
    assert_eq!(view.stats.new_available, 1);
    assert_eq!(flow.progress().daily.day, 1);
    let stored = flow.progress().card(&first).expect("first card");
    assert!(stored.review.due.0 > answer_time.now.0);
}

#[test]
fn shown_answer_without_a_card_is_ignored() {
    let store = TestStore::new(ONE_CARD);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    if let PracticeScreen::Training(training) = &mut flow.view.screen {
        training.card = None;
    }
    let before = flow.progress().clone();
    flow.apply(PracticeAction::ShowAnswer, at(0)).unwrap();
    assert_eq!(flow.progress(), &before);
    assert!(!flow.has_unsaved());
}

#[test]
fn snapshot_refreshes_time_dependent_daily_limit_after_midnight() {
    let store = TestStore::new(PGN);
    store.loaded.lock().unwrap().white = RepertoireProgress {
        cards: Default::default(),
        daily: DailyNewCount { day: 0, count: 20 },
    };
    let evening = at(23 * 3_600_000 + 50 * 60_000);
    let morning = at(DAY + 10 * 60_000);
    let mut flow = open_flow_at(&store, Color::White, evening);
    assert_eq!(flow.snapshot(evening).stats.new_available, 0);
    assert_eq!(flow.snapshot(morning).stats.new_available, 2);
}

#[test]
fn snapshot_shares_stats_and_gaps_until_an_answer_changes_stats() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    let first = snapshot(&mut flow);
    let second = snapshot(&mut flow);
    assert!(Arc::ptr_eq(&first.stats, &second.stats));
    assert!(Arc::ptr_eq(&first.gaps, &second.gaps));
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    flow.apply(PracticeAction::RevealHint, at(0)).unwrap();
    let hinted = snapshot(&mut flow);
    assert!(Arc::ptr_eq(&first.stats, &hinted.stats));
    assert!(Arc::ptr_eq(&first.gaps, &hinted.gaps));
    answer(&mut flow, "e4");
    let answered = snapshot(&mut flow);
    assert!(!Arc::ptr_eq(&first.stats, &answered.stats));
    assert!(Arc::ptr_eq(&first.gaps, &answered.gaps));
}

#[test]
fn snapshot_refreshes_result_stats_when_the_day_changes() {
    let store = TestStore::new(ONE_CARD);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    let before = snapshot(&mut flow);
    let old_stats = match &before.screen {
        PracticeScreen::Result(result) => result.stats.clone(),
        _ => panic!("expected result"),
    };
    let after = flow.snapshot(at(DAY));
    match after.screen {
        PracticeScreen::Result(result) => {
            assert!(!Arc::ptr_eq(&old_stats, &result.stats));
        }
        _ => panic!("expected result"),
    }
}

#[test]
fn changing_colour_saves_old_progress_first_then_opens_new_colour() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::SetColor(Color::White), at(0))
        .unwrap();
    assert!(matches!(
        snapshot(&mut flow).screen,
        PracticeScreen::Overview
    ));
    assert!(flow.take_open_request(at(0)).is_none());
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    assert!(flow.has_unsaved());
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .unwrap();
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .unwrap();
    let loading = snapshot(&mut flow);
    assert!(matches!(
        loading.screen,
        PracticeScreen::Loading(Color::Black)
    ));
    assert_eq!(loading.color, Color::White);
    assert!(flow.take_open_request(at(1)).is_none());
    let save = flow.take_save_request().expect("old colour save first");
    let saved = save.run(&store);
    flow.take_save_result(saved);
    assert_eq!(store.saved_colours(), vec![Color::White]);
    assert!(!flow.has_unsaved());
    let request = flow.take_open_request(at(1)).expect("black open");
    assert_eq!(request.order(), 1);
    assert_eq!(request.color(), Color::Black);
    let result = request.run(&store);
    assert_eq!(result.order(), 1);
    assert_eq!(result.color(), Color::Black);
    flow.take_open_result(result, at(1)).unwrap();
    let duplicate = PracticeOpenResult {
        order: 99,
        color: Color::Black,
        outcome: Err(Arc::new(PracticeError::NoCurrentCard)),
    };
    assert!(flow.take_open_result(duplicate, at(1)).is_ok());
    let opened = snapshot(&mut flow);
    assert_eq!(opened.color, Color::Black);
    assert!(matches!(opened.screen, PracticeScreen::Overview));
    flow.apply(PracticeAction::StartSession, at(1)).unwrap();
    let first = card(&mut flow);
    assert_eq!(first.position.turn(), Color::Black);
    assert_eq!(first.line, vec!["e4".to_owned()]);
}

#[test]
fn colour_open_keeps_old_colour_on_failure_and_ignores_stale_results() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    store.fail_next_read();
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .unwrap();
    let request = flow.take_open_request(at(1)).expect("black open");
    let result = request.run(&store);
    assert!(flow.take_open_result(result, at(1)).is_err());
    let failed = snapshot(&mut flow);
    assert_eq!(failed.color, Color::White);
    assert!(matches!(failed.screen, PracticeScreen::Overview));
    assert!(failed.open_error.is_some());
    assert!(flow.take_open_request(at(1)).is_none());

    flow.apply(PracticeAction::SetColor(Color::Black), at(2))
        .unwrap();
    let request = flow.take_open_request(at(2)).expect("black open again");
    assert_eq!(request.color(), Color::Black);
    let stale_order = request.order();
    let mismatched = PracticeOpenResult {
        order: stale_order + 99,
        color: Color::Black,
        outcome: Err(Arc::new(PracticeError::NoCurrentCard)),
    };
    assert!(flow.take_open_result(mismatched, at(2)).is_ok());
    flow.apply(PracticeAction::SetColor(Color::White), at(2))
        .unwrap();
    let returned = snapshot(&mut flow);
    assert_eq!(returned.color, Color::White);
    assert!(matches!(returned.screen, PracticeScreen::Overview));
    let stale = request.run(&store);
    flow.take_open_result(stale, at(2)).unwrap();
    let still_open = snapshot(&mut flow);
    assert_eq!(still_open.color, Color::White);
    assert!(matches!(still_open.screen, PracticeScreen::Overview));
    flow.apply(PracticeAction::SetColor(Color::Black), at(2))
        .unwrap();
    let current = flow.take_open_request(at(2)).expect("new black open");
    assert_eq!(current.order(), stale_order + 1);
    let result = current.run(&store);
    assert_eq!(result.order(), stale_order + 1);
    assert_eq!(result.color(), Color::Black);
    flow.take_open_result(result, at(2)).unwrap();
    let done = snapshot(&mut flow);
    assert_eq!(done.color, Color::Black);
    assert!(matches!(done.screen, PracticeScreen::Overview));
}

#[test]
fn loading_colour_ignores_every_action_but_colour() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    let second = card(&mut flow).key;
    let progress_before = flow.progress().clone();
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .unwrap();
    let position = after_e4_e5();
    let move_now = played(&position, "Nf3");
    for action in [
        PracticeAction::SetMode(SessionMode::WholeLines),
        PracticeAction::StartSession,
        PracticeAction::RevealHint,
        PracticeAction::ShowAnswer,
        PracticeAction::Answer(move_now),
        PracticeAction::Next,
        PracticeAction::BackToOverview,
        PracticeAction::RetrySave,
    ] {
        flow.apply(action, at(1)).unwrap();
    }
    let state = snapshot(&mut flow);
    assert!(matches!(
        state.screen,
        PracticeScreen::Loading(Color::Black)
    ));
    assert_eq!(state.mode, SessionMode::SinglePositions);
    assert_eq!(flow.progress(), &progress_before);
    assert!(flow.take_save_request().is_some());

    flow.apply(PracticeAction::SetColor(Color::White), at(1))
        .unwrap();
    let restored = snapshot(&mut flow);
    assert_eq!(restored.color, Color::White);
    match restored.screen {
        PracticeScreen::Training(training) => {
            assert_eq!(training.card.expect("card").key, second);
            assert_eq!(training.totals.correct, 1);
        }
        other => panic!("expected old training, got {other:?}"),
    }
}

#[test]
fn open_result_without_a_matching_target_is_ignored() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .unwrap();
    let request = flow.take_open_request(at(1)).unwrap();
    flow.desired_open = None;
    let result = request.run(&store);
    assert!(flow.take_open_result(result, at(1)).is_ok());
    assert_eq!(flow.snapshot(at(1)).color, Color::White);
}

#[test]
fn choosing_open_colour_while_loading_returns_without_reopening() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .unwrap();
    let request = flow.take_open_request(at(1)).expect("black open");
    flow.apply(PracticeAction::SetColor(Color::White), at(1))
        .unwrap();
    let returned = snapshot(&mut flow);
    assert_eq!(returned.color, Color::White);
    assert!(matches!(returned.screen, PracticeScreen::Overview));
    assert!(flow.take_open_request(at(1)).is_none());
    let stale = request.run(&store);
    flow.take_open_result(stale, at(1)).unwrap();
    let after = snapshot(&mut flow);
    assert_eq!(after.color, Color::White);
    assert!(matches!(after.screen, PracticeScreen::Overview));
}

#[test]
fn failed_old_save_cancels_colour_switch_and_keeps_old_colour() {
    let store = TestStore::new(PGN);
    store.fail_next();
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .unwrap();
    let save = flow.take_save_request().expect("old colour save");
    let failed = save.run(&store);
    flow.take_save_result(failed);
    let view = snapshot(&mut flow);
    assert_eq!(view.color, Color::White);
    assert!(matches!(view.screen, PracticeScreen::Training(_)));
    assert!(matches!(view.save, PracticeSaveState::Failed(_)));
    assert!(flow.has_unsaved());
    assert!(flow.take_open_request(at(1)).is_none());
}

#[test]
fn missing_session_is_safe_and_empty_repertoire_finishes_immediately() {
    let store = TestStore::new(ONE_CARD);
    let mut flow = open_flow(&store, Color::White);
    let error = flow
        .apply(
            PracticeAction::Answer(played(&Chess::default(), "e4")),
            at(0),
        )
        .unwrap_err();
    assert!(matches!(error, PracticeError::NoCurrentCard));
    assert!(matches!(
        snapshot(&mut flow).screen,
        PracticeScreen::Overview
    ));
    flow.apply(PracticeAction::RevealHint, at(0)).unwrap();
    flow.apply(PracticeAction::ShowAnswer, at(0)).unwrap();
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    flow.apply(PracticeAction::BackToOverview, at(0)).unwrap();
    flow.apply(PracticeAction::RetrySave, at(0)).unwrap();
    assert!(matches!(snapshot(&mut flow).save, PracticeSaveState::Idle));

    let empty_store = TestStore::new("*");
    let mut empty = open_flow(&empty_store, Color::White);
    empty.apply(PracticeAction::StartSession, at(0)).unwrap();
    assert!(matches!(
        snapshot(&mut empty).screen,
        PracticeScreen::Result(_)
    ));
}

#[test]
fn stray_actions_without_training_feedback_or_result_card_are_ignored() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    answer(&mut flow, "e4");
    flow.apply(PracticeAction::RevealHint, at(0)).unwrap();
    assert_eq!(training(&mut flow).hint_level, None);
    assert!(matches!(
        training(&mut flow).feedback,
        Some(PracticeFeedback::Correct { .. })
    ));

    let one_store = TestStore::new(ONE_CARD);
    let mut one = open_flow(&one_store, Color::White);
    one.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut one, "e4");
    one.apply(PracticeAction::Next, at(0)).unwrap();
    assert!(matches!(
        snapshot(&mut one).screen,
        PracticeScreen::Result(_)
    ));
    one.apply(PracticeAction::RevealHint, at(0)).unwrap();
    one.apply(PracticeAction::ShowAnswer, at(0)).unwrap();
    assert!(matches!(
        snapshot(&mut one).screen,
        PracticeScreen::Result(_)
    ));
}

#[test]
fn save_and_open_requests_and_results_are_send() {
    fn assert_send<T: Send>() {}
    assert_send::<PracticeSaveRequest>();
    assert_send::<PracticeSaveResult>();
    assert_send::<PracticeOpenRequest>();
    assert_send::<PracticeOpenResult>();
    assert_send::<PracticeAction>();
}

#[test]
fn flow_snapshot_contains_notice_and_repertoire_from_open() {
    let store = TestStore::new(ONE_CARD);
    let opened =
        OpenedRepertoire::open(Path::new("/games/rep.pgn"), Color::White, &store, at(0)).unwrap();
    let mut flow = PracticeFlow::new(opened, "named.pgn", at(0));
    assert_eq!(snapshot(&mut flow).repertoire_name, "named.pgn");
    assert!(snapshot(&mut flow).notice.is_none());
}

#[test]
fn flow_keeps_the_loaded_progress_notice_in_its_state() {
    let mut store = TestStore::new(ONE_CARD);
    store.notice = Some(PracticeNotice::NewerVersion {
        path: PathBuf::from("new.progress.json"),
        version: 4,
    });
    let mut flow = open_flow(&store, Color::White);
    assert_eq!(snapshot(&mut flow).notice, store.notice);
}

/// Answers the only card correctly, so that it becomes due later; returns when.
fn learn_one_card(flow: &mut PracticeFlow) -> Timestamp {
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(flow, "e4");
    flow.apply(PracticeAction::Next, at(0)).unwrap();
    let due = snapshot(flow).stats.next_due.expect("due later");
    assert!(due.0 > 0);
    due
}

#[test]
fn the_overview_says_how_long_until_the_next_card_only_when_nothing_is_left() {
    let mut flow = open_flow(&TestStore::new(ONE_CARD), Color::White);
    assert!(snapshot(&mut flow).stats.has_cards_now(), "a new card");
    let due = learn_one_card(&mut flow);
    let view = snapshot(&mut flow);
    assert!(!view.stats.has_cards_now());
    let wait = Duration::from_millis(due.0.unsigned_abs());
    assert_eq!(view.next_due_in, Some(wait));

    let mut second = Timestamp(due.0 - 1);
    let view = flow.snapshot(PracticeTime::utc(second));
    assert_eq!(view.next_due_in, Some(Duration::from_millis(1)));
    second.0 += 1;
    let view = flow.snapshot(PracticeTime::utc(second));
    assert_eq!((view.stats.due_today, view.next_due_in), (1, None));
    assert!(view.stats.has_cards_now(), "a learned card is due");
}

#[test]
fn a_waiting_time_is_not_shown_while_new_cards_are_left() {
    let mut flow = open_flow(&TestStore::new(PGN), Color::White);
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    answer(&mut flow, "e4");
    flow.apply(PracticeAction::BackToOverview, at(0)).unwrap();
    let view = snapshot(&mut flow);
    assert!(view.stats.next_due.is_some() && view.stats.has_cards_now());
    assert_eq!(view.next_due_in, None);
}

#[test]
fn every_session_meets_other_replies() {
    let store =
        TestStore::new("1. e4 e5 (1... c5 2. Nf3) (1... e6 2. d4) (1... c6 2. Nc3) 2. Nf3 *");
    let line_at = |millis: i64| {
        let mut flow = open_flow_at(&store, Color::White, at(millis));
        flow.apply(PracticeAction::SetMode(SessionMode::WholeLines), at(millis))
            .unwrap();
        flow.apply(PracticeAction::StartSession, at(millis))
            .unwrap();
        answer_at(&mut flow, "e4", at(millis));
        flow.apply(PracticeAction::Next, at(millis)).unwrap();
        card(&mut flow).line
    };
    let lines: std::collections::BTreeSet<_> = (0..20).map(|step| line_at(step * 977)).collect();
    assert!(lines.len() > 1, "{lines:?}");
}

#[test]
fn a_save_is_due_from_the_answer_until_it_is_written_or_fails() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    assert!(!flow.is_save_due());
    flow.apply(PracticeAction::StartSession, at(0)).unwrap();
    assert!(!flow.is_save_due(), "nothing answered yet");
    answer(&mut flow, "e4");
    assert!(flow.is_save_due());
    store.fail_next();
    let request = flow.take_save_request().expect("save");
    flow.take_save_result(request.run(&store));
    assert!(
        flow.has_unsaved() && !flow.is_save_due(),
        "waits for the user"
    );
    assert!(matches!(
        flow.save_error().map(AsRef::as_ref),
        Some(PracticeError::Write { .. })
    ));
    flow.apply(PracticeAction::RetrySave, at(0)).unwrap();
    assert!(flow.is_save_due() && flow.save_error().is_none());
    let request = flow.take_save_request().expect("save");
    flow.take_save_result(request.run(&store));
    assert!(!flow.is_save_due());
}

#[test]
fn a_notice_stays_until_another_side_is_opened() {
    let mut store = TestStore::new(ONE_CARD);
    let newer = Some(PracticeNotice::NewerVersion {
        path: PathBuf::from("new.progress.json"),
        version: 4,
    });
    store.notice.clone_from(&newer);
    let mut flow = open_flow(&store, Color::White);
    let reopen = |flow: &mut PracticeFlow, store: &TestStore| {
        let request = flow.take_open_request(at(0)).expect("open");
        flow.take_open_result(request.run(store), at(0)).unwrap();
        snapshot(flow).notice
    };
    store.notice = None;
    flow.reload();
    assert_eq!(reopen(&mut flow, &store), newer, "the same side again");
    flow.apply(PracticeAction::SetColor(Color::Black), at(0))
        .unwrap();
    assert_eq!(reopen(&mut flow, &store), None);
    store.notice.clone_from(&newer);
    flow.reload();
    assert_eq!(reopen(&mut flow, &store), newer, "something new");
}

/// Compares with games in which 1... c5 was played ten times.
fn compared(request: &ComparisonRequest) -> CoverageReport {
    let found = request.run(|position| {
        let Ok(c5) = "c5".parse::<San>().expect("san").to_move(position) else {
            return Ok::<_, PracticeError>(Vec::new());
        };
        Ok(vec![PlayedMove {
            chess_move: c5,
            san: "c5".to_owned(),
            games: 10,
        }])
    });
    found.expect("report")
}

fn reopen(flow: &mut PracticeFlow, store: &TestStore) {
    let request = flow.take_open_request(at(1)).expect("open request");
    flow.take_open_result(request.run(store), at(1))
        .expect("opened");
}

fn found(report: &CoverageReport) -> (String, CoverageReport) {
    ("Masters".to_owned(), report.clone())
}

const fn running(done: usize) -> GameComparison {
    GameComparison::Running { done, total: 2 }
}

fn done() -> GameComparison {
    GameComparison::Done {
        database: "Masters".to_owned(),
    }
}

#[test]
fn a_comparison_with_games_stays_until_the_repertoire_changes() {
    let mut store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    assert_eq!(snapshot(&mut flow).comparison, GameComparison::None);
    let before = snapshot(&mut flow).gaps;
    let request = flow.compare_games();
    assert_eq!(request.positions(), 2, "after 1. e4 and after 2. Nf3");
    assert_eq!(snapshot(&mut flow).comparison, running(0));
    flow.comparison_goes_on(request.order(), 1);
    assert_eq!(snapshot(&mut flow).comparison, running(1));
    let report = compared(&request);
    assert_ne!(report, *before);
    assert!(flow.finish_comparison(request.order(), Some(found(&report))));
    assert_eq!(*snapshot(&mut flow).gaps, report);
    assert_eq!(snapshot(&mut flow).comparison, done());

    // Reading the same file again keeps the result, a changed file does not.
    flow.reload();
    reopen(&mut flow, &store);
    assert_eq!(*snapshot(&mut flow).gaps, report);
    assert_eq!(snapshot(&mut flow).comparison, done());
    store.pgn = "1. e4 e5 2. Nf3 *".to_owned();
    flow.reload();
    reopen(&mut flow, &store);
    assert_ne!(*snapshot(&mut flow).gaps, report);
    assert_eq!(snapshot(&mut flow).comparison, GameComparison::None);
}

#[test]
fn the_other_colour_needs_its_own_comparison() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    let request = flow.compare_games();
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .expect("colour");
    reopen(&mut flow, &store);
    assert_eq!(snapshot(&mut flow).comparison, GameComparison::None);
    let gaps = snapshot(&mut flow).gaps;
    let late = compared(&request);
    assert!(!flow.finish_comparison(request.order(), Some(found(&late))));
    assert_eq!(snapshot(&mut flow).gaps, gaps);
}

#[test]
fn a_comparison_that_ends_while_a_colour_opens_is_kept_when_the_opening_fails() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    let request = flow.compare_games();
    flow.apply(PracticeAction::SetColor(Color::Black), at(1))
        .expect("colour");
    let report = compared(&request);
    assert!(flow.finish_comparison(request.order(), Some(found(&report))));
    flow.open_stopped();
    let view = snapshot(&mut flow);
    assert_eq!((&*view.gaps, view.comparison), (&report, done()));
}

#[test]
fn a_stopped_or_failed_comparison_leaves_the_gaps_alone() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    let gaps = snapshot(&mut flow).gaps;
    let stopped = flow.compare_games();
    flow.stop_comparison();
    assert_eq!(snapshot(&mut flow).comparison, GameComparison::None);
    assert!(!flow.finish_comparison(stopped.order(), Some(found(&compared(&stopped)))));
    let old = flow.compare_games();
    let failed = flow.compare_games();
    assert!(!flow.finish_comparison(old.order(), Some(found(&compared(&old)))));
    flow.comparison_goes_on(old.order(), 2);
    assert_eq!(snapshot(&mut flow).comparison, running(0));
    assert!(flow.finish_comparison(failed.order(), None));
    let view = snapshot(&mut flow);
    assert_eq!((view.gaps, view.comparison), (gaps, GameComparison::None));

    // Stopping when nothing runs keeps a finished comparison.
    let request = flow.compare_games();
    let report = compared(&request);
    assert!(flow.finish_comparison(request.order(), Some(found(&report))));
    flow.stop_comparison();
    assert_eq!(snapshot(&mut flow).comparison, done());
}
