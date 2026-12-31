use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use kingfisher_domain::practice_openings::schedule_review::{
    CardState, ReviewGrade, Timestamp, new_card,
};
use shakmaty::san::San;
use shakmaty::{Chess, Color, Move, Position};

use super::read_repertoire::synthetic_cards;
use super::*;
use crate::practice_openings::{RepertoireRef, UtcOffset};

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
    progress.sync(rep.cards(), PracticeTime::utc(now));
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
    assert_eq!(
        rep.card(&PositionKey::of(&Chess::default()))
            .unwrap()
            .position,
        *rep.position(&root).unwrap()
    );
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
    let report = rep.coverage();
    assert!(report.gaps.iter().all(|gap| !gap.line.is_empty()));
}

#[test]
fn progress_sync_keeps_unchanged_and_temporarily_missing_cards() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let now = Timestamp(1_000_000);
    let mut progress = synced_progress(&rep, now);
    let first = rep.cards()[0].key.clone();
    progress
        .record_review(&first, ReviewGrade::Good, PracticeTime::utc(now))
        .unwrap();
    let saved = progress.card(&first).unwrap().clone();
    let shortened = repertoire("1. e4 e5 2. Nf3", Color::White);
    progress.sync(shortened.cards(), PracticeTime::utc(Timestamp(now.0 + 1)));
    assert_eq!(progress.card(&first).unwrap().review, saved.review);
    assert_eq!(progress.cards.len(), rep.cards().len());
    assert!(progress.card(&rep.cards()[2].key).is_some());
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
        .record_review(&missing, ReviewGrade::Good, PracticeTime::utc(now))
        .unwrap_err();
    assert!(matches!(error, PracticeError::UnknownCard));
}

#[test]
fn record_review_counts_new_cards_per_day_and_resets_when_clock_moves_back() {
    let rep = repertoire("1. e4 e5 2. Nf3", Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let first = rep.cards()[0].key.clone();
    progress
        .record_review(&first, ReviewGrade::Good, PracticeTime::utc(Timestamp(100)))
        .unwrap();
    assert_eq!(
        progress.new_cards_today(PracticeTime::utc(Timestamp(200))),
        1
    );
    assert_eq!(progress.daily.day, 0);
    assert_eq!(
        progress.new_cards_today(PracticeTime::utc(Timestamp(DAY))),
        0
    );
    progress.sync(rep.cards(), PracticeTime::utc(Timestamp(DAY + 5)));
    assert_eq!(progress.daily, DailyNewCount { day: 1, count: 0 });
    progress.sync(rep.cards(), PracticeTime::utc(Timestamp(0)));
    assert_eq!(progress.daily, DailyNewCount { day: 0, count: 0 });
    let learned = progress.card(&first).unwrap().review.clone();
    assert!(is_due(&learned, Timestamp(100_000_000)));
}

#[test]
fn day_boundaries_and_card_states_are_derived_without_a_clock() {
    let utc = UtcOffset::utc();
    assert_eq!(day_of(Timestamp(-1), utc), -1);
    assert_eq!(day_of(Timestamp(DAY - 1), utc), 0);
    assert_eq!(day_of(Timestamp(DAY), utc), 1);
    assert_eq!(day_of(Timestamp(DAY + 23 * 60 * 60 * 1000), utc), 1);
    assert!(is_new(&new_card(Timestamp(0))));
    assert!(!is_due(&new_card(Timestamp(0)), Timestamp(100)));
    let mut learned = new_card(Timestamp(0));
    learned.state = CardState::Review;
    learned.reps = 1;
    learned.due = Timestamp(50);
    assert!(is_due(&learned, Timestamp(50)));
    assert!(!is_due(&learned, Timestamp(49)));
}

fn reviewed_progress(rep: &Repertoire) -> RepertoireProgress {
    let now = Timestamp(0);
    let mut progress = synced_progress(rep, now);
    let second = rep.cards()[1].key.clone();
    let third = rep.cards()[2].key.clone();
    progress
        .record_review(&second, ReviewGrade::Easy, PracticeTime::utc(now))
        .unwrap();
    progress
        .record_review(
            &third,
            ReviewGrade::Again,
            PracticeTime::utc(Timestamp(100)),
        )
        .unwrap();
    progress
        .record_review(
            &third,
            ReviewGrade::Again,
            PracticeTime::utc(Timestamp(200)),
        )
        .unwrap();
    progress
}

#[test]
fn stats_count_due_learned_new_and_difficult_lines() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let progress = reviewed_progress(&rep);
    let third = rep.cards()[2].key.clone();
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(1000)), DailyLimit(3));
    assert_eq!(stats.total, 3);
    assert_eq!(stats.learned, 1);
    assert_eq!(stats.due_today, 0);
    assert_eq!(stats.new_available, 1);
    assert!(stats.next_due.is_some());
    assert_eq!(stats.difficult_lines.len(), 1);
    assert_eq!(stats.difficult_lines[0].card, third);
    assert_eq!(stats.difficult_lines[0].mistakes, 2);
    assert_eq!(
        stats.difficult_lines[0].line,
        vec!["e4", "e5", "Nf3", "Nc6"]
    );
}

#[test]
fn stats_show_due_cards_and_ignore_cards_without_progress() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let progress = reviewed_progress(&rep);
    let later = progress.stats(
        &rep,
        PracticeTime::utc(Timestamp(100_000_000_000)),
        DailyLimit(5),
    );
    assert_eq!(later.due_today, 2);
    assert_eq!(later.new_available, 1);
    assert!(later.next_due.is_none());
    let mut broken = progress;
    broken.cards.remove(&rep.cards()[0].key);
    assert_eq!(
        broken
            .stats(&rep, PracticeTime::utc(Timestamp(0)), DailyLimit(20))
            .learned,
        1
    );
}

#[test]
fn session_due_cards_come_first_then_limited_new_cards() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let second = rep.cards()[1].key.clone();
    progress
        .record_review(&second, ReviewGrade::Good, PracticeTime::utc(Timestamp(0)))
        .unwrap();
    let now = Timestamp(100 * DAY);
    let session = PracticeSession::start(
        rep,
        progress,
        SessionOptions {
            daily_new_limit: DailyLimit(1),
            ..SessionOptions::default()
        },
        PracticeTime::utc(now),
    );
    assert_eq!(current_key(&session), second);
    assert_eq!(session.totals().remaining, 2);
}

#[test]
fn session_accepts_alternative_answers_of_the_repertoire() {
    let pgn = "[Event \"A\"]\n1. e4 c5 2. Nf3 *\n\n[Event \"B\"]\n1. Nf3 d6 2. e4 *";
    let rep = repertoire(pgn, Color::White);
    let mut session = PracticeSession::start(
        rep.clone(),
        synced_progress(&rep, Timestamp(0)),
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    );
    let key = current_key(&session);
    assert_eq!(key, PositionKey::of(&Chess::default()));
    let alt = move_from_san(&rep, &key, "Nf3");
    let outcome = session
        .answer(&alt, PracticeTime::utc(Timestamp(1)))
        .unwrap();
    assert!(outcome.correct);
    assert_eq!(outcome.played_san.as_deref(), Some("Nf3"));
    assert_eq!(outcome.expected.len(), 2);
    assert!(!outcome.repeated);
    assert!(outcome.next.is_some());
}

fn two_card_line_session() -> (Repertoire, PracticeSession) {
    let line = repertoire("1. e4 e5 2. Nf3", Color::White);
    let session = PracticeSession::start(
        line.clone(),
        synced_progress(&line, Timestamp(0)),
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    );
    (line, session)
}

#[test]
fn wrong_answer_shows_the_expected_move_and_counts_one_mistake() {
    let (line, mut session) = two_card_line_session();
    let first = line.cards()[0].key.clone();
    let wrong = move_from_san(&line, &first, "a3");
    let outcome = session
        .answer(&wrong, PracticeTime::utc(Timestamp(10)))
        .unwrap();
    assert!(!outcome.correct);
    assert!(outcome.repeated);
    assert_eq!(outcome.played_san.as_deref(), Some("a3"));
    assert_eq!(outcome.expected[0].san, "e4");
    assert_eq!(current_key(&session), line.cards()[1].key);
    assert_eq!(session.totals().wrong, 1);
    assert_eq!(session.totals().streak, 0);
}

#[test]
fn wrong_card_is_repeated_later_and_correct_answers_restore_learning() {
    let (line, mut session) = two_card_line_session();
    let first = line.cards()[0].key.clone();
    let wrong = move_from_san(&line, &first, "a3");
    session
        .answer(&wrong, PracticeTime::utc(Timestamp(10)))
        .unwrap();
    let correct_second = line.cards()[1].expected[0].chess_move;
    session
        .answer(&correct_second, PracticeTime::utc(Timestamp(20)))
        .unwrap();
    assert_eq!(current_key(&session), first);
    let outcome = session
        .answer(
            &move_from_san(&line, &first, "e4"),
            PracticeTime::utc(Timestamp(30)),
        )
        .unwrap();
    assert!(outcome.correct);
    assert!(outcome.next.is_none());
    assert_eq!(session.totals().correct, 2);
    let stored = session.progress().card(&first).unwrap();
    assert_eq!(stored.mistakes, 1);
    assert_eq!(stored.reviews, 2);
    assert_eq!(stored.review.state, CardState::Review);
}

fn ambiguous_session() -> PracticeSession {
    let pgn = "[Event \"A\"]\n1. e4 c5 2. Nf3 *\n\n[Event \"B\"]\n1. Nf3 d6 2. e4 *";
    let rep = repertoire(pgn, Color::White);
    PracticeSession::start(
        rep.clone(),
        synced_progress(&rep, Timestamp(0)),
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    )
}

#[test]
fn hints_reveal_piece_and_square_levels_before_the_answer() {
    let mut session = ambiguous_session();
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
}

#[test]
fn third_hint_reveals_the_answer_and_answering_resets_hints() {
    let mut session = ambiguous_session();
    let _ = session.next_hint();
    let _ = session.next_hint();
    let three = session.next_hint().unwrap();
    assert!(matches!(three, Hint::Answer { ref moves } if moves.len() == 2));
    assert_eq!(three.level(), HintLevel::Three);
    assert_eq!(session.next_hint(), None);
    assert_eq!(session.totals().hint_level, Some(HintLevel::Three));
    let key = current_key(&session);
    let rep = session.repertoire().clone();
    session
        .answer(
            &move_from_san(&rep, &key, "e4"),
            PracticeTime::utc(Timestamp(1)),
        )
        .unwrap();
    assert_eq!(session.hint_level(), None);
}

#[test]
fn session_without_cards_rejects_answer_and_shown_answer() {
    let rep = repertoire("*", Color::White);
    let mut session = PracticeSession::start(
        rep,
        RepertoireProgress::new(),
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    );
    assert!(session.current().is_none());
    assert!(session.next_hint().is_none());
    assert!(matches!(
        session.reveal_answer(PracticeTime::utc(Timestamp(0))),
        Err(PracticeError::NoCurrentCard)
    ));
    let wrong = Chess::default().legal_moves().into_iter().next().unwrap();
    assert!(matches!(
        session.answer(&wrong, PracticeTime::utc(Timestamp(0))),
        Err(PracticeError::NoCurrentCard)
    ));
}

#[test]
fn session_shown_answer_costs_again_and_repeats_the_card() {
    let line = repertoire("1. e4 e5 2. Nf3", Color::White);
    let mut session = PracticeSession::start(
        line.clone(),
        synced_progress(&line, Timestamp(0)),
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    );
    let first = current_key(&session);
    session
        .reveal_answer(PracticeTime::utc(Timestamp(1)))
        .unwrap();
    assert_eq!(current_key(&session), line.cards()[1].key);
    let stored = session.progress().card(&first).unwrap();
    assert_eq!(stored.reviews, 1);
    assert_eq!(stored.mistakes, 1);
    assert_eq!(session.totals().wrong, 1);
    assert_eq!(session.totals().correct, 0);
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
        PracticeTime::utc(Timestamp(0)),
    );
    let outcome = session
        .answer(
            &move_from_san(&line, &current_key(&session), "e4"),
            PracticeTime::utc(Timestamp(1)),
        )
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "e5");
    assert_eq!(current_key(&session), line.cards()[1].key);
    let outcome = session
        .answer(
            &move_from_san(&line, &current_key(&session), "Nf3"),
            PracticeTime::utc(Timestamp(2)),
        )
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "Nc6");
    assert_eq!(current_key(&session), line.cards()[2].key);
    let outcome = session
        .answer(
            &move_from_san(&line, &current_key(&session), "Bb5"),
            PracticeTime::utc(Timestamp(3)),
        )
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
            PracticeTime::utc(Timestamp(0)),
        );
        let key = current_key(&session);
        let outcome = session
            .answer(
                &move_from_san(&rep, &key, "e4"),
                PracticeTime::utc(Timestamp(1)),
            )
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
        PracticeTime::utc(Timestamp(0)),
    );
    let key = current_key(&session);
    let outcome = session
        .answer(
            &move_from_san(&rep, &key, "Nf3"),
            PracticeTime::utc(Timestamp(1)),
        )
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "Nf6");
    let key = current_key(&session);
    let outcome = session
        .answer(
            &move_from_san(&rep, &key, "Ng1"),
            PracticeTime::utc(Timestamp(2)),
        )
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "Ng8");
    assert!(outcome.next.is_none());
}

#[test]
fn coverage_reports_opponent_replies_without_an_answer_in_the_tree() {
    let rep = repertoire("1. e4 e5", Color::White);
    let report = rep.coverage();
    assert_eq!(report.gaps.len(), 1);
    let gap = &report.gaps[0];
    assert_eq!(gap.opponent_move, "e5");
    assert_eq!(gap.line, vec!["e4", "e5"]);
    assert_eq!(
        gap.position,
        key_after("1. e4 e5", Color::White, &["e4", "e5"])
    );
    assert_eq!(gap.games, None);
    let answered = repertoire("1. e4 e5 2. Nf3", Color::White);
    assert!(answered.coverage().gaps.is_empty());
}

/// The replies played after 1. e4, nothing anywhere else.
fn after_e4(games: &[(&str, u64)]) -> impl Fn(&Chess) -> Result<Vec<PlayedMove>, PracticeError> {
    let at = key_after("1. e4", Color::White, &["e4"]);
    move |position| {
        if PositionKey::of(position) != at {
            return Ok(Vec::new());
        }
        let played = games.iter().map(|(san, games)| PlayedMove {
            chess_move: san.parse::<San>().unwrap().to_move(position).unwrap(),
            san: (*san).to_owned(),
            games: *games,
        });
        Ok(played.collect())
    }
}

fn gaps_after_e4(pgn: &str, games: &[(&str, u64)]) -> Vec<(String, Option<u64>)> {
    let report = repertoire(pgn, Color::White).coverage_in_games(after_e4(games));
    let gaps = report.unwrap().gaps;
    gaps.into_iter()
        .map(|gap| (gap.line.join(" "), gap.games))
        .collect()
}

fn gap(line: &str, games: u64) -> (String, Option<u64>) {
    (line.to_owned(), Some(games))
}

#[test]
fn games_reveal_unknown_replies_and_order_the_gaps_by_how_often_they_come() {
    let games = [("c5", 50), ("e5", 100), ("e6", 60)];
    let answered = "1. e4 e5 2. Nf3";
    assert_eq!(
        gaps_after_e4(answered, &games),
        [gap("e4 e6", 60), gap("e4 c5", 50)]
    );
    let known = "1. e4 e5 (1... c5) (1... a6)";
    assert_eq!(
        gaps_after_e4(known, &games),
        [
            gap("e4 e5", 100),
            gap("e4 e6", 60),
            gap("e4 c5", 50),
            ("e4 a6".to_owned(), None)
        ]
    );
}

#[test]
fn a_gap_leads_to_where_the_missing_moves_belong() {
    let rep = repertoire("1. e4 e5", Color::White);
    let report = rep.coverage_in_games(after_e4(&[("e5", 9), ("c5", 8)]));
    let gaps = report.unwrap().gaps;
    let after = |line: &[&str]| key_after("1. e4 e5", Color::White, line);
    assert_eq!(gaps[0].position, after(&["e4", "e5"]));
    assert_eq!(gaps[1].position, after(&["e4"]));
    assert_eq!(gaps[1].opponent_move, "c5");
}

#[test]
fn rare_replies_are_no_gaps() {
    let answered = "1. e4 e5 2. Nf3";
    // One in twenty games is common enough, one game less is not.
    assert_eq!(
        gaps_after_e4(answered, &[("e5", 95), ("c5", 5)]),
        [gap("e4 c5", 5)]
    );
    assert_eq!(gaps_after_e4(answered, &[("e5", 96), ("c5", 5)]), []);
    assert_eq!(
        gaps_after_e4(answered, &[("c5", 3), ("e6", 2)]),
        [gap("e4 c5", 3)]
    );
}

#[test]
fn an_error_while_counting_games_ends_the_search() {
    let rep = repertoire("1. e4 e5", Color::White);
    let result = rep.coverage_in_games(|_| Err(PracticeError::Stopped));
    assert!(matches!(result, Err(PracticeError::Stopped)));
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
        _repertoire: RepertoireRef<'_>,
        _keys: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        Ok(ProgressLoad {
            progress: self.progress.clone(),
            notice: self.notice.clone(),
        })
    }

    fn save_progress(
        &self,
        _repertoire: RepertoireRef<'_>,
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
    let opened = OpenedRepertoire::open(
        Path::new("/games/rep.pgn"),
        Color::White,
        &store,
        PracticeTime::utc(Timestamp(10)),
    )
    .unwrap();
    assert_eq!(opened.path(), Path::new("/games/rep.pgn"));
    assert_eq!(opened.pgn(), pgn);
    assert!(matches!(
        opened.notice,
        Some(PracticeNotice::UnreadableFile { .. })
    ));
    assert!(opened.progress.card(&rep.cards()[0].key).is_some());
    let mut session =
        opened.start_session(SessionOptions::default(), PracticeTime::utc(Timestamp(10)));
    let key = current_key(&session);
    let played = move_from_san(&opened.repertoire, &key, "e4");
    session
        .answer(&played, PracticeTime::utc(Timestamp(20)))
        .unwrap();
    opened.save_progress(&store, session.progress()).unwrap();
    assert_eq!(
        store.saved.lock().unwrap().as_ref(),
        Some(session.progress())
    );
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test measures session start latency"
)]
fn fifty_thousand_cards_start_a_session_quickly() {
    let rep = synthetic_cards(50_000);
    let progress = synced_progress(&rep, Timestamp(0));
    let started = Instant::now();
    let session = PracticeSession::start(
        rep,
        progress,
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    );
    let elapsed = started.elapsed();
    assert!(session.current().is_some());
    assert_eq!(session.totals().remaining, 20);
    assert!(
        elapsed.as_millis() < 1_000,
        "session start took {elapsed:?}"
    );
}

#[test]
fn position_keys_have_stable_text_and_display() {
    let key = PositionKey::of(&Chess::default());
    assert_eq!(key.as_str(), key.as_str());
    assert_eq!(format!("{key}"), key.as_str());
    assert_eq!(key, key.clone());
}

#[test]
fn null_moves_in_a_repertoire_pgn_are_ignored_safely() {
    let rep = repertoire("1. e4 -- 2. d4 *", Color::White);
    assert_eq!(rep.color(), Color::White);
    assert!(rep.position(&PositionKey::of(&Chess::default())).is_some());
    let _ = rep.coverage();
}

#[test]
fn hard_lines_are_sorted_by_mistakes_lapses_difficulty_and_key() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let now = Timestamp(0);
    let mut progress = synced_progress(&rep, now);
    let first = rep.cards()[0].key.clone();
    let second = rep.cards()[1].key.clone();
    let third = rep.cards()[2].key.clone();
    progress
        .record_review(&first, ReviewGrade::Again, PracticeTime::utc(now))
        .unwrap();
    progress
        .record_review(&second, ReviewGrade::Again, PracticeTime::utc(Timestamp(1)))
        .unwrap();
    progress
        .record_review(&second, ReviewGrade::Again, PracticeTime::utc(Timestamp(2)))
        .unwrap();
    progress
        .record_review(&third, ReviewGrade::Good, PracticeTime::utc(Timestamp(3)))
        .unwrap();
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(4)), DailyLimit(20));
    assert_eq!(stats.difficult_lines.len(), 2);
    assert_eq!(stats.difficult_lines[0].card, second);
    assert_eq!(stats.difficult_lines[1].card, first);
    let encoded = format!("{progress:?}");
    assert!(encoded.contains("difficulty"));
}

#[test]
fn stats_choose_the_earliest_future_due_time() {
    let rep = repertoire("1. e4 e5 2. Nf3", Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let first = rep.cards()[0].key.clone();
    let second = rep.cards()[1].key.clone();
    progress
        .record_review(&first, ReviewGrade::Easy, PracticeTime::utc(Timestamp(10)))
        .unwrap();
    progress
        .record_review(
            &second,
            ReviewGrade::Easy,
            PracticeTime::utc(Timestamp(1000)),
        )
        .unwrap();
    let earliest = progress
        .card(&first)
        .unwrap()
        .review
        .due
        .min(progress.card(&second).unwrap().review.due);
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(11)), DailyLimit(20));
    assert_eq!(stats.learned, 2);
    assert_eq!(stats.next_due, Some(earliest));
    assert_eq!(stats.due_today, 0);
}

#[test]
fn fresh_progress_syncs_cards_inside_session_start() {
    let rep = repertoire("1. e4 e5 2. Nf3", Color::White);
    let session = PracticeSession::start(
        rep.clone(),
        RepertoireProgress::new(),
        SessionOptions {
            daily_new_limit: DailyLimit(1),
            ..SessionOptions::default()
        },
        PracticeTime::utc(Timestamp(0)),
    );
    assert_eq!(current_key(&session), rep.cards()[0].key);
    assert_eq!(session.totals().remaining, 1);
}

#[test]
fn hints_deduplicate_roles_and_square_lists() {
    let rep = repertoire("1. e4 *\n\n1. d4 *", Color::White);
    let mut session = PracticeSession::start(
        rep,
        synced_progress(
            &Repertoire::from_pgn("1. e4 *\n\n1. d4 *", Color::White),
            Timestamp(0),
        ),
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    );
    let one = session.next_hint().unwrap();
    assert_eq!(
        one,
        Hint::Piece {
            roles: vec![shakmaty::Role::Pawn]
        }
    );
    let two = session.next_hint().unwrap();
    assert_eq!(two.level(), HintLevel::Two);
    assert_eq!(session.hint_level(), Some(HintLevel::Two));
    assert_eq!(
        two,
        Hint::Squares {
            from: vec![shakmaty::Square::E2, shakmaty::Square::D2],
            to: vec![shakmaty::Square::E4, shakmaty::Square::D4],
        }
    );
}

#[test]
fn stats_on_a_cyclic_repertoire_terminate_and_keep_the_first_line() {
    let pgn = "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 *";
    let rep = repertoire(pgn, Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let root = rep.cards()[0].key.clone();
    progress
        .record_review(&root, ReviewGrade::Again, PracticeTime::utc(Timestamp(1)))
        .unwrap();
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(2)), DailyLimit(20));
    assert_eq!(stats.difficult_lines.len(), 1);
    assert!(stats.difficult_lines[0].line.is_empty());
}

#[test]
fn line_search_handles_empty_targets_and_merged_transpositions() {
    let rep = repertoire("1. e4 *", Color::White);
    assert!(rep.lines_to(&BTreeSet::new()).is_empty());
    let pgn = "[Event \"A\"]\n1. e4 c5 2. Nf3 d6 *\n\n[Event \"B\"]\n1. Nf3 c5 2. e4 d6 *";
    let merged = repertoire(pgn, Color::White);
    let target = key_after(pgn, Color::White, &["e4", "c5", "Nf3", "d6"]);
    let lines = merged.lines_to(&BTreeSet::from([target.clone()]));
    assert_eq!(
        lines.get(&target).map(Vec::as_slice),
        Some(
            &[
                "e4".to_owned(),
                "c5".to_owned(),
                "Nf3".to_owned(),
                "d6".to_owned()
            ][..]
        )
    );
}

#[test]
fn difficult_lines_with_equal_mistakes_compare_lapses_and_difficulty() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let now = Timestamp(0);
    let mut progress = synced_progress(&rep, now);
    let first = rep.cards()[0].key.clone();
    let second = rep.cards()[1].key.clone();
    progress
        .record_review(&first, ReviewGrade::Again, PracticeTime::utc(now))
        .unwrap();
    progress
        .record_review(&second, ReviewGrade::Again, PracticeTime::utc(now))
        .unwrap();
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(1)), DailyLimit(20));
    assert_eq!(stats.difficult_lines.len(), 2);
}

#[test]
fn cyclic_line_tracing_finds_paths_and_skips_seen_nodes() {
    let pgn = "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 *";
    let rep = repertoire(pgn, Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let second = key_after(pgn, Color::White, &["Nf3", "Nf6"]);
    progress
        .record_review(&second, ReviewGrade::Again, PracticeTime::utc(Timestamp(1)))
        .unwrap();
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(2)), DailyLimit(20));
    assert_eq!(stats.difficult_lines.len(), 1);
    assert_eq!(stats.difficult_lines[0].line, vec!["Nf3", "Nf6"]);
}

#[test]
fn due_cards_with_equal_due_times_keep_repertoire_order() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6", Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let second = rep.cards()[1].key.clone();
    let third = rep.cards()[2].key.clone();
    progress
        .record_review(&second, ReviewGrade::Good, PracticeTime::utc(Timestamp(0)))
        .unwrap();
    progress
        .record_review(&third, ReviewGrade::Good, PracticeTime::utc(Timestamp(0)))
        .unwrap();
    let session = PracticeSession::start(
        rep,
        progress,
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(100 * DAY)),
    );
    assert_eq!(current_key(&session), second);
}

#[test]
fn hint_levels_select_good_hard_and_again_review_grades() {
    let rep = repertoire("1. e4 e5 2. Nf3 *", Color::White);
    let key = rep.cards()[0].key.clone();
    let run = |hints: usize| {
        let mut session = PracticeSession::start(
            rep.clone(),
            RepertoireProgress::default(),
            SessionOptions::default(),
            PracticeTime::utc(Timestamp(0)),
        );
        for _ in 0..hints {
            let _ = session.next_hint();
        }
        let move_value = rep.cards()[0].expected[0].chess_move;
        session
            .answer(&move_value, PracticeTime::utc(Timestamp(0)))
            .unwrap();
        session.progress().card(&key).unwrap().review.clone()
    };
    assert_eq!(run(0).state, CardState::Learning);
    assert_eq!(run(1).state, CardState::Learning);
    assert_eq!(run(2).state, CardState::Learning);
    let three = run(3);
    assert_eq!(three.state, CardState::Learning);
    assert!(three.due < run(1).due);
}

#[test]
fn learned_counts_only_scheduler_review_and_relearning_states() {
    let rep = repertoire("1. e4 *", Color::White);
    let key = rep.cards()[0].key.clone();
    let learned = |grade: ReviewGrade| {
        let mut progress = RepertoireProgress::new();
        progress.sync(rep.cards(), PracticeTime::utc(Timestamp(0)));
        progress
            .record_review(&key, grade, PracticeTime::utc(Timestamp(0)))
            .unwrap();
        progress
            .stats(&rep, PracticeTime::utc(Timestamp(1)), DailyLimit(20))
            .learned
    };
    assert_eq!(learned(ReviewGrade::Good), 0);
    assert_eq!(learned(ReviewGrade::Again), 0);
    assert_eq!(learned(ReviewGrade::Easy), 1);
    let mut relearn = RepertoireProgress::new();
    relearn.sync(rep.cards(), PracticeTime::utc(Timestamp(0)));
    relearn
        .record_review(&key, ReviewGrade::Easy, PracticeTime::utc(Timestamp(0)))
        .unwrap();
    relearn
        .record_review(&key, ReviewGrade::Again, PracticeTime::utc(Timestamp(1)))
        .unwrap();
    assert_eq!(
        relearn
            .stats(&rep, PracticeTime::utc(Timestamp(2)), DailyLimit(20))
            .learned,
        1
    );
}

#[test]
fn whole_line_non_due_cards_do_not_change_schedule_and_extra_new_cards_end_line() {
    let rep = repertoire("1. e4 e5 2. Nf3 Nc6 3. Bb5", Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    let second = rep.cards()[1].key.clone();
    progress
        .record_review(&second, ReviewGrade::Easy, PracticeTime::utc(Timestamp(0)))
        .unwrap();
    let before = progress.card(&second).unwrap().review.clone();
    let session_time = Timestamp(DAY);
    let mut session = PracticeSession::start(
        rep.clone(),
        progress,
        SessionOptions {
            mode: SessionMode::WholeLines,
            daily_new_limit: DailyLimit(1),
            ..SessionOptions::default()
        },
        PracticeTime::utc(session_time),
    );
    let root = rep.cards()[0].key.clone();
    let root_move = rep.cards()[0].expected[0].chess_move;
    let outcome = session
        .answer(&root_move, PracticeTime::utc(Timestamp(DAY + 1)))
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "e5");
    assert_eq!(current_key(&session), second);
    let second_move = rep.cards()[1].expected[0].chess_move;
    let outcome = session
        .answer(&second_move, PracticeTime::utc(Timestamp(DAY + 2)))
        .unwrap();
    assert_eq!(outcome.opponent_move.unwrap().san, "Nc6");
    assert!(outcome.next.is_none());
    let after = session.progress().card(&second).unwrap().review.clone();
    assert_eq!(after, before);
    let third = rep.cards()[2].key.clone();
    assert_eq!(session.progress().card(&third).unwrap().reviews, 0);
    assert_eq!(session.progress().card(&root).unwrap().reviews, 1);
}

#[test]
fn local_day_boundaries_follow_the_offset_and_survive_daylight_saving() {
    let spring_before = Timestamp(1_774_745_940_000);
    let spring_after = Timestamp(1_774_746_060_000);
    let autumn_before = Timestamp(1_792_889_940_000);
    let autumn_after = Timestamp(1_792_890_060_000);
    let cet = UtcOffset::from_minutes(60).unwrap();
    let cest = UtcOffset::from_minutes(120).unwrap();
    assert_eq!(day_of(spring_before, cet), day_of(spring_after, cest));
    assert_eq!(day_of(autumn_before, cest), day_of(autumn_after, cet));
    let late = Timestamp(1_774_737_000_000);
    assert_ne!(day_of(late, cet), day_of(late, cest));
    assert_eq!(UtcOffset::from_minutes(14 * 60 + 1), None);
    assert_eq!(UtcOffset::from_minutes(-14 * 60 - 1), None);
    assert_eq!(cet.minutes(), 60);
    assert_eq!(
        PracticeTime::new(spring_before, cet).day(),
        day_of(spring_before, cet)
    );
}

#[test]
fn daily_new_count_uses_the_local_offset() {
    let cet = UtcOffset::from_minutes(60).unwrap();
    let cest = UtcOffset::from_minutes(120).unwrap();
    let midnight = Timestamp(1_774_740_600_000);
    let local = PracticeTime::new(midnight, cet);
    assert_eq!(local.day(), day_of(midnight, cet));
    assert_ne!(local.day(), day_of(midnight, UtcOffset::utc()));
    let rep = repertoire("1. e4 *", Color::White);
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), local);
    let key = rep.cards()[0].key.clone();
    progress
        .record_review(&key, ReviewGrade::Good, local)
        .unwrap();
    assert_eq!(
        progress.new_cards_today(PracticeTime::new(midnight, cest)),
        1
    );
    assert_eq!(progress.new_cards_today(PracticeTime::utc(midnight)), 0);
}

#[test]
fn many_difficult_cards_share_one_line_search() {
    let mut pgn = String::new();
    for file in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        pgn.push_str(&format!(
            "[Event \"x\"]\n\n1. {file}3 h6 2. {file}4 h5 *\n\n"
        ));
    }
    let rep = repertoire(&pgn, Color::White);
    let mut progress = synced_progress(&rep, Timestamp(0));
    for card in rep.cards().iter().skip(1) {
        progress.cards.get_mut(&card.key).unwrap().mistakes = 1;
    }
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(1)), DailyLimit(20));
    assert!(!stats.difficult_lines.is_empty());
    assert!(
        stats
            .difficult_lines
            .iter()
            .all(|line| !line.line.is_empty())
    );
}

#[test]
fn no_hint_shows_good_and_first_intervals_grow_gently() {
    let rep = repertoire("1. e4 e5 2. Nf3 *", Color::White);
    let mut progress = RepertoireProgress::default();
    let mut time = Timestamp(20_000 * DAY + 3_600_000);
    let mut intervals = Vec::new();
    for _ in 0..6 {
        let mut session = PracticeSession::start(
            rep.clone(),
            progress.clone(),
            SessionOptions::default(),
            PracticeTime::utc(time),
        );
        let card = session.current().unwrap();
        let played = rep.expected_moves(&card.key)[0].chess_move;
        session.answer(&played, PracticeTime::utc(time)).unwrap();
        let due = session.progress().card(&card.key).unwrap().review.due;
        intervals.push((due.0 - time.0) as f64 / DAY as f64);
        progress = session.progress().clone();
        progress.cards.retain(|key, _| *key == card.key);
        time = due;
    }
    println!("intervals: {intervals:?}");
    assert!(
        intervals[0] < 0.05,
        "first step should be minutes: {intervals:?}"
    );
    assert!(
        (2.0..=5.0).contains(&intervals[1]),
        "first day interval should be about 2-4 days: {intervals:?}"
    );
    for pair in intervals[1..5].windows(2) {
        let growth = pair[1] / pair[0];
        assert!(
            (1.5..5.0).contains(&growth),
            "growth should stay around 2-4, not 9: {intervals:?}"
        );
    }
}

#[test]
fn shown_solution_is_repeated_and_not_counted_as_correct() {
    let rep = repertoire("1. e4 *", Color::White);
    let mut session = PracticeSession::start(
        rep.clone(),
        RepertoireProgress::default(),
        SessionOptions::default(),
        PracticeTime::utc(Timestamp(0)),
    );
    while session.next_hint().is_some() {}
    let card = session.current().unwrap();
    let played = rep.expected_moves(&card.key)[0].chess_move;
    let outcome = session
        .answer(&played, PracticeTime::utc(Timestamp(1)))
        .unwrap();
    assert!(!outcome.correct);
    assert!(outcome.repeated);
    assert_eq!(outcome.next.unwrap().key, card.key);
    assert_eq!(session.totals().correct, 0);
    assert_eq!(session.totals().wrong, 1);
    assert_eq!(session.totals().streak, 0);
    let stored = session.progress().card(&card.key).unwrap();
    assert_eq!(stored.mistakes, 1);
    assert_eq!(stored.reviews, 1);
}
#[test]
fn newer_progress_notice_prevents_saving_and_writability_is_reported() {
    let pgn = "1. e4 *".to_owned();
    let rep = repertoire(&pgn, Color::White);
    let store = MemoryPracticeStore {
        pgn,
        progress: RepertoireProgress::default(),
        notice: Some(PracticeNotice::NewerVersion {
            path: PathBuf::from("newer"),
            version: 99,
        }),
        saved: Mutex::new(None),
    };
    let opened = OpenedRepertoire::open(
        Path::new("/games/rep.pgn"),
        Color::White,
        &store,
        PracticeTime::utc(Timestamp(0)),
    )
    .unwrap();
    assert!(
        !ProgressLoad {
            progress: RepertoireProgress::default(),
            notice: store.notice.clone(),
        }
        .is_writable()
    );
    assert!(
        ProgressLoad {
            progress: RepertoireProgress::default(),
            notice: None,
        }
        .is_writable()
    );
    opened.save_progress(&store, &opened.progress).unwrap();
    assert!(store.saved.lock().unwrap().is_none());
    assert_eq!(opened.repertoire.cards().len(), rep.cards().len());
}

#[test]
fn stats_count_missing_progress_cards_as_new_available() {
    let rep = repertoire("1. e4 e5 2. Nf3", Color::White);
    let progress = RepertoireProgress::new();
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(0)), DailyLimit(2));
    assert_eq!(stats.total, 2);
    assert_eq!(stats.new_available, 2);
}

#[test]
fn stats_count_cards_with_lapses_but_no_mistakes_as_difficult() {
    let rep = repertoire("1. e4 *", Color::White);
    let key = rep.cards()[0].key.clone();
    let mut progress = synced_progress(&rep, Timestamp(0));
    let entry = progress.cards.get_mut(&key).unwrap();
    entry.mistakes = 0;
    entry.review.lapses = 1;
    let stats = progress.stats(&rep, PracticeTime::utc(Timestamp(1)), DailyLimit(20));
    assert_eq!(stats.difficult_lines.len(), 1);
    assert_eq!(stats.difficult_lines[0].card, key);
    assert_eq!(stats.difficult_lines[0].lapses, 1);
}

#[test]
fn is_new_requires_new_state_and_zero_repetitions() {
    let mut card = new_card(Timestamp(0));
    assert!(is_new(&card));
    card.reps = 1;
    assert!(!is_new(&card));
    let mut card = new_card(Timestamp(0));
    card.state = CardState::Review;
    assert!(!is_new(&card));
}
