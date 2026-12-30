use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use kingfisher_domain::schedule_review::{
    CardState, ReviewGrade, Timestamp, new_card,
};
use shakmaty::san::San;
use shakmaty::{Chess, Color, Move, Position};

use super::read_repertoire::synthetic_cards;
use super::*;

const DAY: i64 = 24 * 60 * 60 * 1000;

fn repertoire(pgn: &str, color: Color) -> Repertoire {
    Repertoire::from_pgn(pgn, color)
}

fn key_after(pgn: &str, color: Color, path: &[&str]) -> PositionKey {
    let rep = repertoire(pgn, color);
    let mut position = Chess::default();
    let mut key = None;
    for token in path {
        let parsed: San = token.parse().unwrap();
        let mv = parsed.to_move(&position).unwrap();
        position = position.play(mv).unwrap();
        key = Some(PositionKey::of(&position));
    }
    let key = key.unwrap();
    assert!(rep.position(&key).is_some());
    key
}

fn move_from_san(rep: &Repertoire, key: &PositionKey, san: &str) -> Move {
    let position = rep.position(key).unwrap();
    let parsed: San = san.parse().unwrap();
    parsed.to_move(position).unwrap()
}

fn current_key(session: &PracticeSession) -> PositionKey {
    session.current().unwrap().key
}

fn synced_progress(rep: &Repertoire, now: Timestamp) -> RepertoireProgress {
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), now);
    progress
}

#[test]
fn transpositions_merge_into_one_card_with_all_alternatives() {
    let pgn = "[Event \"A\"]\n1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 *\n\n\
               [Event \"B\"]\n1. Nf3 d6 2. e4 c5 3. d4 cxd4 4. Nxd4 *";
    let rep = repertoire(pgn, Color::White);
    let root = PositionKey::of(&Chess::default());
    let root_card = rep.card(&root).unwrap();
    let root_sans: Vec<&str> = root_card.expected.iter().map(|m| m.san.as_str()).collect();
    assert_eq!(root_sans, vec!["e4", "Nf3"]);
    let target_a = key_after(pgn, Color::White, &["e4", "c5", "Nf3", "d6", "d4", "cxd4"]);
    let target_b = key_after(pgn, Color::White, &["Nf3", "d6", "e4", "c5", "d4", "cxd4"]);
    assert_eq!(target_a, target_b);
    let card = rep.card(&target_a).unwrap();
    assert_eq!(card.expected.len(), 1);
    assert_eq!(card.expected[0].san, "Nxd4");
    assert_eq!(rep.card(&PositionKey::of(&Chess::default())).unwrap().position, *rep.position(&root).unwrap());
    assert!(rep.expected_moves(&root).iter().any(|m| m.san == "Nf3"));
    assert!(rep.card(&key_after(pgn, Color::White, &["e4"])).is_none());
}

#[test]
fn cycles_terminate_when_building_cards_and_coverage() {
    let pgn = "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 *";
    let rep = repertoire(pgn, Color::White);
    assert_eq!(rep.cards().len(), 2);
    let root = PositionKey::of(&Chess::default());
    let card = rep.card(&root).unwrap();
    assert_eq!(card.expected.len(), 1);
    assert_eq!(card.expected[0].san, "Nf3");
    let report = rep.coverage(None);
    assert!(report.gaps.iter().all(|gap| !gap.line.is_empty()));
}

#[test]
fn progress_sync_keeps_unchanged_cards_and_prunes_removed_ones() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let now = Timestamp(1_000_000);
    let mut progress = synced_progress(&rep, now);
    let first = rep.cards()[0].key.clone();
    progress.record_review(&first, ReviewGrade::Good, now).unwrap();
    let saved = progress.card(&first).unwrap().clone();
    let shortened = repertoire("1. e4 e5 2. Nf3", Color::White);
    progress.sync(shortened.cards(), Timestamp(now.0 + 1));
    assert_eq!(progress.card(&first).unwrap().review, saved.review);
    assert_eq!(progress.cards.len(), shortened.cards().len());
    assert!(progress.card(&rep.cards()[2].key).is_none());
    let mut other_position = Chess::default();
    let d4 = other_position
        .legal_moves()
        .into_iter()
        .find(|mv| mv.to() == shakmaty::Square::D4 && mv.from() == Some(shakmaty::Square::D2))
        .unwrap();
    other_position = other_position.play(d4).unwrap();
    let missing = PositionKey::of(&other_position);
    assert!(progress.card(&missing).is_none());
    let error = progress
        .record_review(&missing, ReviewGrade::Good, now)
        .unwrap_err();
    assert!(matches!(error, PracticeError::UnknownCard));
}

#[test]
fn record_review_counts_new_cards_per_day_and_resets_when_clock_moves_back() {
    let rep = repertoire("1. e4 e5 2. Nf3", Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let first = rep.cards()[0].key.clone();
    progress.record_review(&first, ReviewGrade::Good, Timestamp(100)).unwrap();
    assert_eq!(progress.new_cards_today(Timestamp(200)), 1);
    assert_eq!(progress.daily.day, 0);
    assert_eq!(progress.new_cards_today(Timestamp(DAY)), 0);
    progress.sync(rep.cards(), Timestamp(DAY + 5));
    assert_eq!(progress.daily, DailyNewCount { day: 1, count: 0 });
    progress.sync(rep.cards(), Timestamp(0));
    assert_eq!(progress.daily, DailyNewCount { day: 0, count: 0 });
    assert_eq!(day_of(Timestamp(-1)), -1);
    assert_eq!(day_of(Timestamp(DAY - 1)), 0);
    assert_eq!(day_of(Timestamp(DAY)), 1);
    assert!(is_new(&new_card(Timestamp(0))));
    assert!(!is_due(&new_card(Timestamp(0)), Timestamp(100)));
    let learned = progress.card(&first).unwrap().review.clone();
    assert!(is_due(&learned, Timestamp(100_000_000)));
}

#[test]
fn stats_count_due_learned_new_and_difficult_lines() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let now = Timestamp(0);
    let mut progress = synced_progress(&rep, now);
    let root = rep.cards()[0].key.clone();
    let second = rep.cards()[1].key.clone();
    let third = rep.cards()[2].key.clone();
    progress.record_review(&second, ReviewGrade::Good, now).unwrap();
    progress.record_review(&third, ReviewGrade::Again, Timestamp(100)).unwrap();
    progress.record_review(&third, ReviewGrade::Again, Timestamp(200)).unwrap();
    let stats = progress.stats(&rep, Timestamp(1000), DailyLimit(3));
    assert_eq!(stats.total, 3);
    assert_eq!(stats.learned, 2);
    assert_eq!(stats.due_today, 0);
    assert_eq!(stats.new_available, 1);
    assert!(stats.next_due.is_some());
    assert_eq!(stats.difficult_lines.len(), 1);
    assert_eq!(stats.difficult_lines[0].card, third);
    assert_eq!(stats.difficult_lines[0].mistakes, 2);
    assert_eq!(stats.difficult_lines[0].line, vec!["e4", "e5", "Nf3", "Nc6"]);
    let later = progress.stats(&rep, Timestamp(100_000_000), DailyLimit(5));
    assert_eq!(later.due_today, 2);
    assert_eq!(later.new_available, 1);
    assert!(later.next_due.is_none());
    let mut broken = progress.clone();
    broken.cards.remove(&root);
    assert_eq!(broken.stats(&rep, now, DailyLimit(20)).learned, 2);
}

#[tokio::test]
async fn session_due_cards_come_first_then_limited_new_cards() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let second = rep.cards()[1].key.clone();
    progress.record_review(&second, ReviewGrade::Good, Timestamp(0)).unwrap();
    let now = Timestamp(100 * DAY);
    let session = PracticeSession::start(
        rep.clone(),
        progress,
        SessionOptions {
            daily_new_limit: DailyLimit(1),
            ..SessionOptions::default()
        },
        now,
    );
    assert_eq!(current_key(&session), second);
    assert_eq!(session.totals().remaining, 2);
}

#[test]
fn session_answers_accept_alternatives_and_repeat_wrong_cards_later() {
    let pgn = "[Event \"A\"]\n1. e4 c5 2. Nf3 *\n\n[Event \"B\"]\n1. Nf3 d6 2. e4 *";
    let rep = repertoire(pgn, Color::White);
    let progress = synced_progress(&rep, Timestamp(0));
    let mut session = PracticeSession::start(rep.clone(), progress, SessionOptions::default(), Timestamp(0));
    let key = current_key(&session);
    assert_eq!(key, PositionKey::of(&Chess::default()));
    let alt = move_from_san(&rep, &key, "Nf3");
    let outcome = session.answer(&alt, Timestamp(1)).unwrap();
    assert!(outcome.correct);
    assert_eq!(outcome.played_san.as_deref(), Some("Nf3"));
    assert_eq!(outcome.expected.len(), 2);
    assert!(!outcome.repeated);
    assert!(outcome.next.is_some());

    let line = repertoire("1. e4 e5 2. Nf3", Color::White);
    let progress = synced_progress(&line, Timestamp(0));
    let first = line.cards()[0].key.clone();
    let mut session = PracticeSession::start(line.clone(), progress, SessionOptions::default(), Timestamp(0));
    let wrong = move_from_san(&line, &first, "a3");
    let outcome = session.answer(&wrong, Timestamp(10)).unwrap();
    assert!(!outcome.correct);
    assert!(outcome.repeated);
    assert_eq!(outcome.played_san.as_deref(), Some("a3"));
    assert_eq!(outcome.expected[0].san, "e4");
    assert_eq!(current_key(&session), line.cards()[1].key);
    assert_eq!(session.totals().wrong, 1);
    assert_eq!(session.totals().streak, 0);
    let correct_second = line.cards()[1].expected[0].chess_move;
    let outcome = session.answer(&correct_second, Timestamp(20)).unwrap();
    assert!(outcome.correct);
    assert_eq!(outcome.opponent_move, None);
    assert_eq!(current_key(&session), first);
    let outcome = session.answer(&move_from_san(&line, &first, "e4"), Timestamp(30)).unwrap();
    assert!(outcome.correct);
    assert!(outcome.next.is_none());
    assert_eq!(session.totals().correct, 2);
    assert_eq!(session.totals().best_streak, 2);
    let stored = session.progress().card(&first).unwrap();
    assert_eq!(stored.mistakes, 1);
    assert_eq!(stored.reviews, 2);
    assert_eq!(stored.review.state, CardState::Review);
}

#[test]
fn hints_reveal_piece_squares_and_answer_then_reset() {
    let pgn = "[Event \"A\"]\n1. e4 c5 2. Nf3 *\n\n[Event \"B\"]\n1. Nf3 d6 2. e4 *";
    let rep = repertoire(pgn, Color::White);
    let mut session = PracticeSession::start(
        rep.clone(),
        synced_progress(&rep, Timestamp(0)),
        SessionOptions::default(),
        Timestamp(0),
    );
    assert_eq!(session.hint_level(), None);
    let one = session.next_hint().unwrap();
    assert_eq!(one.level(), HintLevel::One);
    assert_eq!(
        one,
        Hint::Piece {
            roles: vec![shakmaty::Role::Pawn, shakmaty::Role::Knight]
        }
    );
    assert_eq!(session.hint_level(), Some(HintLevel::One));
    let two = session.next_hint().unwrap();
    assert_eq!(
        two,
        Hint::Squares {
            from: vec![shakmaty::Square::E2, shakmaty::Square::G1],
            to: vec![shakmaty::Square::E4, shakmaty::Square::F3],
        }
    );
    let three = session.next_hint().unwrap();
    assert!(matches!(three, Hint::Answer { ref moves } if moves.len() == 2));
    assert_eq!(three.level(), HintLevel::Three);
    assert_eq!(session.next_hint(), None);
    assert_eq!(session.totals().hint_level, Some(HintLevel::Three));
    let key = current_key(&session);
    session
        .answer(&move_from_san(&rep, &key, "e4"), Timestamp(1))
        .unwrap();
    assert_eq!(session.hint_level(), None);
}

#[test]
fn session_without_cards_and_skip_are_harmless() {
    let rep = repertoire("*", Color::White);
    let mut session = PracticeSession::start(
        rep,
        RepertoireProgress::new(),
        SessionOptions::default(),
        Timestamp(0),
    );
    assert!(session.current().is_none());
    assert!(session.next_hint().is_none());
    assert!(session.skip().is_none());
    let wrong = Chess::default()
        .legal_moves()
        .into_iter()
        .next()
        .unwrap();
    assert!(matches!(
        session.answer(&wrong, Timestamp(0)),
        Err(PracticeError::NoCurrentCard)
    ));

    let line = repertoire("1. e4 e5 2. Nf3", Color::White);
    let mut session = PracticeSession::start(
        line.clone(),
        synced_progress(&line, Timestamp(0)),
        SessionOptions::default(),
        Timestamp(0),
    );
    let first = current_key(&session);
    let next = session.skip().unwrap();
    assert_eq!(next.key, line.cards()[1].key);
    assert_eq!(session.progress().card(&first).unwrap().reviews, 0);
    assert!(session.skip().is_none());
}

#[test]
fn whole_lines_play_the_opponents_moves_and_stop_at_the_end() {
    let line = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5", Color::White);
    let mut session = PracticeSession::start(
        line.clone(),
        synced_progress(&line, Timestamp(0)),
        SessionOptions {
            mode: SessionMode::WholeLines,
            ..SessionOptions::default()
        },
        Timestamp(0),
    );
    let outcome = session
        .answer(&move_from_san(&line, &current_key(&session), "e4"), Timestamp(1))
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "e5");
    assert_eq!(current_key(&session), line.cards()[1].key);
    let outcome = session
        .answer(&move_from_san(&line, &current_key(&session), "Nf3"), Timestamp(2))
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "Nc6");
    assert_eq!(current_key(&session), line.cards()[2].key);
    let outcome = session
        .answer(&move_from_san(&line, &current_key(&session), "Bb5"), Timestamp(3))
        .unwrap();
    assert!(outcome.correct);
    assert!(outcome.opponent_move.is_none());
    assert!(outcome.next.is_none());
}

#[test]
fn whole_lines_choose_an_opponent_reply_deterministically_and_avoid_cycles() {
    let pgn = "1. e4 e5 (1... c5) 2. Nf3 *";
    let rep = repertoire(pgn, Color::White);
    let mut seen = Vec::new();
    for seed in [7_u64, 7] {
        let mut session = PracticeSession::start(
            rep.clone(),
            synced_progress(&rep, Timestamp(0)),
            SessionOptions {
                mode: SessionMode::WholeLines,
                random_seed: seed,
                ..SessionOptions::default()
            },
            Timestamp(0),
        );
        let key = current_key(&session);
        let outcome = session
            .answer(&move_from_san(&rep, &key, "e4"), Timestamp(1))
            .unwrap();
        let reply = outcome.opponent_move.unwrap();
        assert!(reply.san == "e5" || reply.san == "c5");
        assert!(outcome.next.is_some());
        seen.push(reply.san);
    }
    assert_eq!(seen[0], seen[1]);
}

#[test]
fn whole_line_mode_stops_at_a_cycle_instead_of_looping_forever() {
    let pgn = "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 *";
    let rep = repertoire(pgn, Color::White);
    let mut session = PracticeSession::start(
        rep.clone(),
        synced_progress(&rep, Timestamp(0)),
        SessionOptions {
            mode: SessionMode::WholeLines,
            ..SessionOptions::default()
        },
        Timestamp(0),
    );
    let key = current_key(&session);
    let outcome = session
        .answer(&move_from_san(&rep, &key, "Nf3"), Timestamp(1))
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "Nf6");
    let key = current_key(&session);
    let outcome = session
        .answer(&move_from_san(&rep, &key, "Ng1"), Timestamp(2))
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "Ng8");
    assert!(outcome.next.is_none());
}

#[test]
fn coverage_reports_tree_gaps_and_popular_replies() {
    let rep = repertoire("1. e4 e5", Color::White);
    let report = rep.coverage(None);
    assert_eq!(report.gaps.len(), 1);
    let gap = &report.gaps[0];
    assert_eq!(gap.opponent_move, "e5");
    assert_eq!(gap.line, vec!["e4", "e5"]);
    assert_eq!(gap.position, key_after("1. e4 e5", Color::White, &["e4", "e5"]));
    assert_eq!(gap.games, None);

    let answered = repertoire("1. e4 e5 2. Nf3", Color::White);
    assert!(answered.coverage(None).gaps.is_empty());
    let provider = MapPopularity::new(
        key_after("1. e4", Color::White, &["e4"]),
        &[("e5", 100), ("c5", 50), ("bad san", 7)],
    );
    let with_stats = answered.coverage(Some(&provider));
    assert_eq!(with_stats.gaps.len(), 1);
    assert_eq!(with_stats.gaps[0].opponent_move, "c5");
    assert_eq!(with_stats.gaps[0].games, Some(50));
    assert_eq!(with_stats.gaps[0].line, vec!["e4", "c5"]);
    let tree_gap = repertoire("1. e4 e5", Color::White).coverage(Some(&provider));
    assert!(tree_gap.gaps.iter().any(|gap| gap.opponent_move == "c5" && gap.games == Some(50)));
    assert!(tree_gap.gaps.iter().any(|gap| gap.opponent_move == "e5" && gap.games == Some(100)));
}

struct MapPopularity {
    at: PositionKey,
    replies: Vec<PlayedMove>,
}

impl MapPopularity {
    fn new(at: PositionKey, entries: &[(&str, u64)]) -> Self {
        Self {
            at,
            replies: entries
                .iter()
                .map(|(san, games)| PlayedMove {
                    san: (*san).to_owned(),
                    games: *games,
                })
                .collect(),
        }
    }
}

impl MovePopularity for MapPopularity {
    fn replies(&self, position: &Chess) -> Vec<PlayedMove> {
        if PositionKey::of(position) == self.at {
            self.replies.clone()
        } else {
            Vec::new()
        }
    }
}

struct MemoryPracticeStore {
    pgn: String,
    progress: RepertoireProgress,
    notice: Option<PracticeNotice>,
    saved: Mutex<Option<RepertoireProgress>>,
}

impl PracticeStore for MemoryPracticeStore {
    fn read_repertoire(&self, _path: &Path) -> Result<String, PracticeError> {
        Ok(self.pgn.clone())
    }

    fn load_progress(
        &self,
        _path: &Path,
        _pgn: &str,
        _keys: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        Ok(ProgressLoad {
            progress: self.progress.clone(),
            notice: self.notice.clone(),
        })
    }

    fn save_progress(
        &self,
        _path: &Path,
        _pgn: &str,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        *self.saved.lock().unwrap() = Some(progress.clone());
        Ok(())
    }
}

#[test]
fn opened_repertoire_loads_syncs_starts_a_session_and_saves() {
    let pgn = "1. e4 e5 2. Nf3".to_owned();
    let rep = repertoire(&pgn, Color::White);
    let mut stored = synced_progress(&rep, Timestamp(0));
    stored.cards.get_mut(&rep.cards()[0].key).unwrap().review = new_card(Timestamp(5));
    let store = MemoryPracticeStore {
        pgn: pgn.clone(),
        progress: stored,
        notice: Some(PracticeNotice::UnreadableFile {
            path: PathBuf::from("p"),
            backup: PathBuf::from("b"),
        }),
        saved: Mutex::new(None),
    };
    let opened = OpenedRepertoire::open(Path::new("/games/rep.pgn"), Color::White, &store, Timestamp(10))
        .unwrap();
    assert_eq!(opened.path(), Path::new("/games/rep.pgn"));
    assert_eq!(opened.pgn(), pgn);
    assert!(matches!(opened.notice, Some(PracticeNotice::UnreadableFile { .. })));
    assert!(opened.progress.card(&rep.cards()[0].key).is_some());
    let mut session = opened.start_session(SessionOptions::default(), Timestamp(10));
    let key = current_key(&session);
    let played = move_from_san(&opened.repertoire, &key, "e4");
    session.answer(&played, Timestamp(20)).unwrap();
    opened.save_progress(&store, session.progress()).unwrap();
    assert_eq!(
        store.saved.lock().unwrap().as_ref(),
        Some(session.progress())
    );
}

#[test]
fn fifty_thousand_cards_start_a_session_quickly() {
    let rep = synthetic_cards(50_000);
    let progress = synced_progress(&rep, Timestamp(0));
    let started = Instant::now();
    let session = PracticeSession::start(
        rep,
        progress,
        SessionOptions::default(),
        Timestamp(0),
    );
    let elapsed = started.elapsed();
    assert!(session.current().is_some());
    assert_eq!(session.totals().remaining, 20);
    assert!(
        elapsed.as_millis() < 100,
        "session start took {elapsed:?}"
    );
}
