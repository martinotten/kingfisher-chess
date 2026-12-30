#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "flow tests walk complete sessions and ordered save sequences"
)]
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use shakmaty::san::San;
use shakmaty::{Chess, Color, Move, Position, Square};

use super::*;
use crate::practice_openings::{
    CardView, Hint, HintLevel, OpenedRepertoire, PositionKey, PracticeError, PracticeNotice,
    PracticeStore, PracticeTime, ProgressLoad, RepertoireRef, Timestamp,
};

const PGN: &str = "1. e4 e5 2. Nf3 Nc6 *";
const ONE_CARD: &str = "1. e4 *";

struct TestStore {
    pgn: String,
    loaded: Mutex<RepertoireProgress>,
    saved: Mutex<Vec<RepertoireProgress>>,
    failures: AtomicUsize,
    notice: Option<PracticeNotice>,
}

impl TestStore {
    fn new(pgn: &str) -> Self {
        Self {
            pgn: pgn.to_owned(),
            loaded: Mutex::new(RepertoireProgress::default()),
            saved: Mutex::new(Vec::new()),
            failures: AtomicUsize::new(0),
            notice: None,
        }
    }

    fn fail_next(&self) {
        self.failures.store(1, Ordering::SeqCst);
    }

    fn writes(&self) -> usize {
        self.saved.lock().unwrap().len()
    }
}

impl PracticeStore for TestStore {
    fn read_repertoire(&self, _path: &Path) -> Result<String, PracticeError> {
        Ok(self.pgn.clone())
    }

    fn load_progress(
        &self,
        _repertoire: RepertoireRef<'_>,
        _keys: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        Ok(ProgressLoad {
            progress: self.loaded.lock().unwrap().clone(),
            notice: self.notice.clone(),
        })
    }

    fn save_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        let failures = self.failures.load(Ordering::SeqCst);
        if failures > 0 {
            self.failures.store(failures - 1, Ordering::SeqCst);
            return Err(PracticeError::Write {
                path: repertoire.path.to_path_buf(),
                source: io::Error::other("disk full"),
            });
        }
        self.saved.lock().unwrap().push(progress.clone());
        *self.loaded.lock().unwrap() = progress.clone();
        Ok(())
    }
}

fn open_flow(store: &TestStore, color: Color) -> PracticeFlow {
    let opened = OpenedRepertoire::open(
        Path::new("/games/rep.pgn"),
        color,
        store,
        PracticeTime::utc(Timestamp(0)),
    )
    .expect("repertoire opens");
    PracticeFlow::new(opened, "rep.pgn", PracticeTime::utc(Timestamp(0)))
}

fn training(flow: &PracticeFlow) -> PracticeTraining {
    match flow.snapshot().screen {
        PracticeScreen::Training(training) => *training,
        other => panic!("expected training, got {other:?}"),
    }
}

fn card(flow: &PracticeFlow) -> CardView {
    training(flow).card.expect("card")
}

fn played(position: &Chess, san: &str) -> Move {
    let parsed: San = san.parse().expect("san");
    parsed.to_move(position).expect("legal move")
}

fn answer(flow: &mut PracticeFlow, san: &str) {
    let position = card(flow).position;
    let mv = played(&position, san);
    flow.apply(PracticeAction::Answer(mv))
        .expect("answer recorded");
}

#[test]
fn overview_session_and_position_context_show_line_last_move_and_turn() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    let overview = flow.snapshot();
    assert!(matches!(overview.screen, PracticeScreen::Overview));
    assert_eq!(overview.repertoire_name, "rep.pgn");
    assert_eq!(overview.color, Color::White);
    assert_eq!(overview.mode, SessionMode::SinglePositions);
    assert_eq!(overview.stats.total, 2);
    assert_eq!(overview.stats.new_available, 2);
    assert!(matches!(overview.save, PracticeSaveState::Idle));
    assert_eq!(overview.notice, None);

    flow.apply(PracticeAction::StartSession).unwrap();
    let first = card(&flow);
    assert!(first.line.is_empty());
    assert_eq!(first.last_move, None);
    assert_eq!(first.position.turn(), Color::White);
    assert_eq!(training(&flow).totals.remaining, 2);
    assert!(training(&flow).hint.is_none());
    assert!(training(&flow).feedback.is_none());

    answer(&mut flow, "e4");
    flow.apply(PracticeAction::Next).unwrap();
    let second = card(&flow);
    assert_eq!(second.position.turn(), Color::White);
    assert_eq!(second.line, vec!["e4".to_owned(), "e5".to_owned()]);
    assert_eq!(second.last_move, Some((Square::E7, Square::E5)));
    assert_eq!(training(&flow).totals.correct, 1);
    assert_eq!(training(&flow).totals.remaining, 1);

    flow.apply(PracticeAction::BackToOverview).unwrap();
    assert!(matches!(flow.snapshot().screen, PracticeScreen::Overview));
    flow.apply(PracticeAction::SetMode(SessionMode::WholeLines))
        .unwrap();
    assert_eq!(flow.snapshot().mode, SessionMode::WholeLines);
    flow.apply(PracticeAction::SetColor(Color::Black)).unwrap();
    assert_eq!(flow.snapshot().color, Color::Black);

    let black_store = TestStore::new(PGN);
    let mut black = open_flow(&black_store, Color::Black);
    black.apply(PracticeAction::StartSession).unwrap();
    let first = card(&black);
    assert_eq!(first.position.turn(), Color::Black);
    assert_eq!(first.line, vec!["e4".to_owned()]);
    assert_eq!(first.last_move, Some((Square::E2, Square::E4)));
}

#[test]
fn hints_walk_three_levels_and_reset_on_next_card() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession).unwrap();
    flow.apply(PracticeAction::RevealHint).unwrap();
    let state = training(&flow);
    assert_eq!(state.hint_level, Some(HintLevel::One));
    assert!(matches!(state.hint, Some(Hint::Piece { .. })));
    assert_eq!(state.totals.hint_level, Some(HintLevel::One));
    flow.apply(PracticeAction::RevealHint).unwrap();
    let state = training(&flow);
    assert_eq!(state.hint_level, Some(HintLevel::Two));
    assert!(matches!(state.hint, Some(Hint::Squares { .. })));
    flow.apply(PracticeAction::RevealHint).unwrap();
    let state = training(&flow);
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
    flow.apply(PracticeAction::RevealHint).unwrap();
    assert_eq!(training(&flow).hint_level, Some(HintLevel::Three));
}

#[test]
fn wrong_answer_reveals_solution_on_request_without_changing_grade() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession).unwrap();
    answer(&mut flow, "d4");
    let state = training(&flow);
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
    let save_before = matches!(flow.snapshot().save, PracticeSaveState::Saving);
    flow.apply(PracticeAction::ShowAnswer).unwrap();
    let state = training(&flow);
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
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saving));

    flow.apply(PracticeAction::ShowAnswer).unwrap();
    assert_eq!(
        training(&flow).feedback,
        Some(PracticeFeedback::Wrong {
            played: Some("d4".to_owned()),
            answer: Some(vec!["e4".to_owned()]),
        })
    );
}

#[test]
fn showing_answer_before_answering_skips_without_grading() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession).unwrap();
    let progress_before = flow.progress().clone();
    flow.apply(PracticeAction::ShowAnswer).unwrap();
    let state = training(&flow);
    assert_eq!(
        state.feedback,
        Some(PracticeFeedback::AnswerShown {
            moves: vec!["e4".to_owned()],
        })
    );
    assert_eq!(flow.progress(), &progress_before);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Idle));
    flow.apply(PracticeAction::ShowAnswer).unwrap();
    assert_eq!(
        training(&flow).feedback,
        Some(PracticeFeedback::AnswerShown {
            moves: vec!["e4".to_owned()],
        })
    );
    flow.apply(PracticeAction::Next).unwrap();
    let second = card(&flow);
    assert_eq!(second.line, vec!["e4".to_owned(), "e5".to_owned()]);
    assert_eq!(training(&flow).totals.correct, 0);
    assert_eq!(training(&flow).totals.wrong, 0);
    assert_eq!(flow.progress(), &progress_before);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Idle));
}

#[test]
fn correct_answers_follow_whole_lines_and_finish_in_result() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::SetMode(SessionMode::WholeLines))
        .unwrap();
    flow.apply(PracticeAction::StartSession).unwrap();
    answer(&mut flow, "e4");
    let state = training(&flow);
    assert_eq!(
        state.feedback,
        Some(PracticeFeedback::Correct {
            played: Some("e4".to_owned()),
            opponent: Some("e5".to_owned()),
        })
    );
    flow.apply(PracticeAction::Next).unwrap();
    assert!(training(&flow).feedback.is_none());
    assert_eq!(training(&flow).totals.correct, 1);
    answer(&mut flow, "Nf3");
    flow.apply(PracticeAction::Next).unwrap();
    match flow.snapshot().screen {
        PracticeScreen::Result(result) => {
            assert_eq!(result.totals.correct, 2);
            assert_eq!(result.totals.remaining, 0);
            assert_eq!(result.stats.total, 2);
        }
        other => panic!("expected result, got {other:?}"),
    }

    let mut transcript = flow.snapshot().screen;
    assert!(matches!(transcript, PracticeScreen::Result(_)));
    flow.apply(PracticeAction::Next).unwrap();
    transcript = flow.snapshot().screen;
    assert!(matches!(transcript, PracticeScreen::Result(_)));
}

#[test]
fn save_requests_rise_in_order_and_stale_results_are_ignored() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    assert!(flow.take_save_request().is_none());
    flow.apply(PracticeAction::StartSession).unwrap();
    answer(&mut flow, "e4");
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saving));
    let first = flow.take_save_request().expect("first save request");
    assert_eq!(first.order(), 1);
    assert!(flow.take_save_request().is_none());
    let first_result = first.run(&store);
    assert_eq!(first_result.order(), 1);
    flow.take_save_result(first_result.clone());
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saved));
    assert_eq!(store.writes(), 1);

    flow.apply(PracticeAction::Next).unwrap();
    answer(&mut flow, "Nf3");
    let second = flow.take_save_request().expect("second save request");
    assert_eq!(second.order(), 2);
    flow.take_save_result(first_result);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saving));
    let expected = second.progress().clone();
    let second_result = second.run(&store);
    flow.take_save_result(second_result);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saved));
    assert_eq!(store.writes(), 2);
    assert_eq!(flow.progress(), &expected);

    let extra_store = TestStore::new(PGN);
    let mut extra = open_flow(&extra_store, Color::White);
    extra.apply(PracticeAction::StartSession).unwrap();
    answer(&mut extra, "e4");
    let request = extra.take_save_request().unwrap();
    let result = request.run(&extra_store);
    extra.take_save_result(result.clone());
    assert!(matches!(extra.snapshot().save, PracticeSaveState::Saved));
    extra.take_save_result(result);
    assert!(matches!(extra.snapshot().save, PracticeSaveState::Saved));
}

#[test]
fn progress_changed_during_a_save_keeps_saving_and_writes_latest_next() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession).unwrap();
    answer(&mut flow, "e4");
    let first = flow.take_save_request().unwrap();
    flow.apply(PracticeAction::Next).unwrap();
    answer(&mut flow, "Nf3");
    assert!(flow.take_save_request().is_none());
    let first_result = first.run(&store);
    flow.take_save_result(first_result);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saving));
    let second = flow.take_save_request().expect("newer save request");
    assert_eq!(second.order(), 2);
    let expected = second.progress().clone();
    let second_result = second.run(&store);
    flow.take_save_result(second_result);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saved));
    assert_eq!(store.writes(), 2);
    assert_eq!(flow.progress(), &expected);
}

#[test]
fn failed_write_is_reported_retried_and_new_progress_supersedes_it() {
    let store = TestStore::new(PGN);
    store.fail_next();
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession).unwrap();
    answer(&mut flow, "e4");
    let first = flow.take_save_request().unwrap();
    let failed = first.run(&store);
    flow.take_save_result(failed);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Failed(_)));
    assert!(flow.take_save_request().is_none());
    flow.apply(PracticeAction::RetrySave).unwrap();
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saving));
    let retry = flow.take_save_request().expect("retry request");
    assert_eq!(retry.order(), 2);
    let result = retry.run(&store);
    flow.take_save_result(result);
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Saved));
    assert_eq!(store.writes(), 1);

    let other_store = TestStore::new(PGN);
    let mut other = open_flow(&other_store, Color::White);
    other.apply(PracticeAction::StartSession).unwrap();
    answer(&mut other, "e4");
    let first = other.take_save_request().unwrap();
    other.apply(PracticeAction::Next).unwrap();
    answer(&mut other, "Nf3");
    let first_result = first.run(&other_store);
    other.take_save_result(first_result);
    assert!(matches!(other.snapshot().save, PracticeSaveState::Saving));
    let second = other.take_save_request().unwrap();
    assert_eq!(second.order(), 2);
    let expected = second.progress().clone();
    let second_result = second.run(&other_store);
    other.take_save_result(second_result);
    assert!(matches!(other.snapshot().save, PracticeSaveState::Saved));
    assert_eq!(other_store.writes(), 2);
    assert_eq!(other.progress(), &expected);
}

#[test]
fn missing_session_is_safe_and_empty_repertoire_finishes_immediately() {
    let store = TestStore::new(ONE_CARD);
    let mut flow = open_flow(&store, Color::White);
    let error = flow
        .apply(PracticeAction::Answer(played(&Chess::default(), "e4")))
        .unwrap_err();
    assert!(matches!(error, PracticeError::NoCurrentCard));
    assert!(matches!(flow.snapshot().screen, PracticeScreen::Overview));
    flow.apply(PracticeAction::RevealHint).unwrap();
    flow.apply(PracticeAction::ShowAnswer).unwrap();
    flow.apply(PracticeAction::Next).unwrap();
    flow.apply(PracticeAction::BackToOverview).unwrap();
    flow.apply(PracticeAction::RetrySave).unwrap();
    assert!(matches!(flow.snapshot().save, PracticeSaveState::Idle));

    let empty_store = TestStore::new("*");
    let mut empty = open_flow(&empty_store, Color::White);
    empty.apply(PracticeAction::StartSession).unwrap();
    assert!(matches!(empty.snapshot().screen, PracticeScreen::Result(_)));
}

#[test]
fn stray_actions_without_training_feedback_or_result_card_are_ignored() {
    let store = TestStore::new(PGN);
    let mut flow = open_flow(&store, Color::White);
    flow.apply(PracticeAction::StartSession).unwrap();
    flow.apply(PracticeAction::Next).unwrap();
    answer(&mut flow, "e4");
    flow.apply(PracticeAction::RevealHint).unwrap();
    assert_eq!(training(&flow).hint_level, None);
    assert!(matches!(
        training(&flow).feedback,
        Some(PracticeFeedback::Correct { .. })
    ));

    let one_store = TestStore::new(ONE_CARD);
    let mut one = open_flow(&one_store, Color::White);
    one.apply(PracticeAction::StartSession).unwrap();
    answer(&mut one, "e4");
    one.apply(PracticeAction::Next).unwrap();
    assert!(matches!(one.snapshot().screen, PracticeScreen::Result(_)));
    one.apply(PracticeAction::RevealHint).unwrap();
    one.apply(PracticeAction::ShowAnswer).unwrap();
    assert!(matches!(one.snapshot().screen, PracticeScreen::Result(_)));
}

#[test]
fn save_requests_and_results_are_send() {
    fn assert_send<T: Send>() {}
    assert_send::<PracticeSaveRequest>();
    assert_send::<PracticeSaveResult>();
    assert_send::<PracticeAction>();
}

#[test]
fn flow_snapshot_contains_notice_and_repertoire_from_open() {
    let store = TestStore::new(ONE_CARD);
    let opened = OpenedRepertoire::open(
        Path::new("/games/rep.pgn"),
        Color::White,
        &store,
        PracticeTime::utc(Timestamp(0)),
    )
    .unwrap();
    let flow = PracticeFlow::new(opened, "named.pgn", PracticeTime::utc(Timestamp(0)));
    assert_eq!(flow.snapshot().repertoire_name, "named.pgn");
    assert!(flow.snapshot().notice.is_none());
}

#[test]
fn flow_keeps_the_loaded_progress_notice_in_its_state() {
    let mut store = TestStore::new(ONE_CARD);
    store.notice = Some(PracticeNotice::NewerVersion {
        path: PathBuf::from("new.progress.json"),
        version: 4,
    });
    let flow = open_flow(&store, Color::White);
    assert_eq!(flow.snapshot().notice, store.notice);
}
