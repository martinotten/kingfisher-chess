use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::parse_pgn::{parse_game, parse_pgn, split_games};

use super::*;
use crate::arrange_tabs::{TabContent, TabId, Tabs};
use crate::edit_game::{EditedGame, GameOrigin};
use crate::locate_game::{FilePlace, FileStamp, FileText, GameKey, OpenedGame};
use crate::remember_choice::{ChoiceStore, MemoryStore};

fn stamp_for(bytes: &[u8]) -> FileStamp {
    let mut hash = [0_u8; 32];
    for (index, byte) in bytes.iter().enumerate() {
        hash[index % 32] ^= byte.wrapping_mul((index as u8).wrapping_add(1));
    }
    FileStamp::new(bytes.len() as u64, Some(1), hash)
}

#[derive(Clone)]
struct FakeFile {
    bytes: Vec<u8>,
    stamp: FileStamp,
}

#[derive(Default)]
struct FakePort {
    files: Mutex<HashMap<PathBuf, FakeFile>>,
    readonly: Mutex<HashSet<PathBuf>>,
    fail_io: Mutex<HashSet<PathBuf>>,
    fail_write_only: Mutex<HashSet<PathBuf>>,
    race: Mutex<HashSet<PathBuf>>,
    plans: Mutex<Vec<SavePlan>>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    write_thread: Mutex<Option<std::thread::ThreadId>>,
}

impl FakePort {
    fn insert(&self, path: &str, bytes: Vec<u8>) -> FileStamp {
        let stamp = stamp_for(&bytes);
        self.files
            .lock()
            .unwrap()
            .insert(PathBuf::from(path), FakeFile { bytes, stamp });
        stamp
    }

    fn remove(&self, path: &str) {
        self.files.lock().unwrap().remove(Path::new(path));
    }

    fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.files
            .lock()
            .unwrap()
            .get(Path::new(path))
            .map(|file| file.bytes.clone())
    }

    fn stamp(&self, path: &str) -> Option<FileStamp> {
        self.files
            .lock()
            .unwrap()
            .get(Path::new(path))
            .map(|file| file.stamp)
    }

    fn mark_readonly(&self, path: &str) {
        self.readonly.lock().unwrap().insert(PathBuf::from(path));
    }

    fn mark_fail_io(&self, path: &str) {
        self.fail_io.lock().unwrap().insert(PathBuf::from(path));
    }

    fn mark_fail_write_only(&self, path: &str) {
        self.fail_write_only
            .lock()
            .unwrap()
            .insert(PathBuf::from(path));
    }

    fn mark_race(&self, path: &str) {
        self.race.lock().unwrap().insert(PathBuf::from(path));
    }

    fn plans(&self) -> Vec<SavePlan> {
        self.plans.lock().unwrap().clone()
    }
}

impl SaveFilePort for FakePort {
    fn read_file(&self, path: &Path) -> Result<Option<ReadFile>, SaveGameError> {
        if self.fail_io.lock().unwrap().contains(path) {
            return Err(SaveGameError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::other("read failed"),
            });
        }
        Ok(self.files.lock().unwrap().get(path).map(|file| ReadFile {
            bytes: file.bytes.clone(),
            stamp: file.stamp,
        }))
    }

    fn write_file(&self, plan: &SavePlan) -> Result<WrittenFile, SaveGameError> {
        *self.write_thread.lock().unwrap() = Some(thread::current().id());
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(active, Ordering::SeqCst);
        for _ in 0..20 {
            thread::yield_now();
        }
        let outcome = self.attempt_write(plan);
        self.active.fetch_sub(1, Ordering::SeqCst);
        outcome
    }
}

impl FakePort {
    fn attempt_write(&self, plan: &SavePlan) -> Result<WrittenFile, SaveGameError> {
        let path = plan.path.clone();
        if self.fail_io.lock().unwrap().contains(&path)
            || self.fail_write_only.lock().unwrap().contains(&path)
        {
            return Err(SaveGameError::Io {
                path,
                source: std::io::Error::other("write failed"),
            });
        }
        if self.readonly.lock().unwrap().contains(&path) {
            return Err(SaveGameError::ReadOnly(path));
        }
        if self.race.lock().unwrap().remove(&path) {
            return Err(SaveGameError::ChangedElsewhere(path));
        }
        let mut files = self.files.lock().unwrap();
        match &plan.expectation {
            PlanExpectation::CreateNew if files.contains_key(&path) => {
                return Err(SaveGameError::AlreadyExists(path));
            }
            PlanExpectation::Replace { expected } => {
                let matches = files
                    .get(&path)
                    .is_some_and(|file| file.stamp.has_same_content(expected));
                if !matches {
                    return Err(SaveGameError::ChangedElsewhere(path));
                }
            }
            PlanExpectation::CreateNew => {}
        }
        let stamp = stamp_for(&plan.bytes);
        files.insert(
            path.clone(),
            FakeFile {
                bytes: plan.bytes.clone(),
                stamp,
            },
        );
        self.plans.lock().unwrap().push(plan.clone());
        Ok(WrittenFile { path, stamp })
    }
}

fn place_for(port: &FakePort, path: &str, index: usize) -> FilePlace {
    let read = port.read_file(Path::new(path)).unwrap().unwrap();
    let file = FileText::decode(Path::new(path), read.bytes, read.stamp).unwrap();
    let ranges = split_games(file.text());
    let slice = file.text().get(ranges[index].clone()).unwrap();
    FilePlace {
        path: PathBuf::from(path),
        index,
        key: GameKey::of_text(slice),
        stamp: read.stamp,
    }
}

fn expect_saved(outcome: SaveOutcome) -> SavedGame {
    match outcome {
        SaveOutcome::Saved(saved) => saved,
        SaveOutcome::NeedsDecision(error) => panic!("expected saved, got {error:?}"),
    }
}

fn expect_decision(outcome: SaveOutcome) -> SaveGameError {
    match outcome {
        SaveOutcome::NeedsDecision(error) => error,
        SaveOutcome::Saved(saved) => panic!("expected decision, got {saved:?}"),
    }
}

fn service() -> SaveService {
    SaveService::new()
}

fn multi_source() -> Vec<u8> {
    let mut source = vec![0xef, 0xbb, 0xbf];
    source.extend_from_slice(
        b"[Event \"One\"]\r\n[White \"A\"]\r\n\r\n1. e4 e5 *\r\n\r\n[Event \"Two\"]\r\n[White \"B\"]\r\n\r\n1. d4 d5 *\r\n\r\n[Event \"Three\"]\r\n[White \"C\"]\r\n\r\n1. c4 c5 *\r\n",
    );
    source
}

fn saved_in_place_fixture() -> (FakePort, SavedGame, Vec<u8>) {
    let port = FakePort::default();
    let original = multi_source();
    port.insert("games.pgn", original);
    let place = place_for(&port, "games.pgn", 1);
    let pgn = "[Event \"Edited\"]\n[White \"E\"]\n\n1. Nf3 Nf6 *".to_owned();
    let saved = expect_saved(
        service()
            .save(&port, SaveRequest::in_place(place, pgn, Revision::from(3)))
            .unwrap(),
    );
    let updated = port.bytes("games.pgn").unwrap();
    (port, saved, updated)
}

#[test]
fn in_place_keeps_bom_and_untouched_games_byte_identical() {
    let (_, _, updated) = saved_in_place_fixture();
    let text = std::str::from_utf8(&updated[3..]).unwrap();
    assert!(updated.starts_with(&[0xef, 0xbb, 0xbf]));
    let first = "[Event \"One\"]\r\n[White \"A\"]\r\n\r\n1. e4 e5 *\r\n\r\n";
    let third = "[Event \"Three\"]\r\n[White \"C\"]\r\n\r\n1. c4 c5 *\r\n";
    assert!(text.starts_with(first));
    assert!(text.ends_with(third));
}

#[test]
fn in_place_uses_the_file_line_ending_and_reports_revision_and_place() {
    let (port, saved, updated) = saved_in_place_fixture();
    let text = std::str::from_utf8(&updated[3..]).unwrap();
    let first = "[Event \"One\"]\r\n[White \"A\"]\r\n\r\n1. e4 e5 *\r\n\r\n";
    let third = "[Event \"Three\"]\r\n[White \"C\"]\r\n\r\n1. c4 c5 *\r\n";
    let middle = &text[first.len()..text.len() - third.len()];
    assert_eq!(
        middle,
        "[Event \"Edited\"]\r\n[White \"E\"]\r\n\r\n1. Nf3 Nf6 *\r\n\r\n"
    );
    assert_eq!(saved.revision, Revision::from(3));
    assert_eq!(saved.place.index, 1);
    assert_eq!(
        saved.place.key,
        GameKey::of_text("[Event \"Edited\"]\r\n[White \"E\"]\r\n\r\n1. Nf3 Nf6 *")
    );
    assert_eq!(saved.place.stamp, port.stamp("games.pgn").unwrap());
    let reopened = parse_pgn(text);
    assert_eq!(reopened.len(), 3);
    assert_eq!(
        reopened[1].tree,
        parse_game("[Event \"Edited\"]\n[White \"E\"]\n\n1. Nf3 Nf6 *").tree
    );
}

#[test]
fn save_plan_contains_finished_bytes_and_expected_stamp() {
    let port = FakePort::default();
    port.insert("g.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "g.pgn", 0);
    let original_stamp = place.stamp;
    service()
        .save(
            &port,
            SaveRequest::in_place(place, "[Event \"B\"]\n\n1. d4 *".into(), Revision::from(1)),
        )
        .unwrap();
    let plans = port.plans();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].path, PathBuf::from("g.pgn"));
    assert_eq!(
        plans[0].expectation,
        PlanExpectation::Replace {
            expected: original_stamp
        }
    );
    assert_eq!(plans[0].bytes, b"[Event \"B\"]\n\n1. d4 *");
}

#[test]
fn windows_1252_file_keeps_untouched_bytes_and_refuses_unrepresentable_character() {
    let port = FakePort::default();
    let mut original = b"[Event \"M\xfcller\"]\r\n[White \"A\"]\r\n\r\n1. e4 *\r\n\r\n".to_vec();
    let first_len = original.len();
    original.extend_from_slice(b"[Event \"Two\"]\r\n[White \"B\"]\r\n\r\n1. d4 *\r\n");
    port.insert("legacy.pgn", original.clone());
    let place = place_for(&port, "legacy.pgn", 1);
    let pgn = "[Event \"Two\"]\r\n[White \"B\"]\r\n\r\n1. d4 Nf6 {Müller} *";
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(place, pgn.into(), Revision::from(2)),
            )
            .unwrap(),
    );
    let updated = port.bytes("legacy.pgn").unwrap();
    assert_eq!(&updated[..first_len], &original[..first_len]);
    assert!(updated[first_len..].contains(&0xfc));
    assert_eq!(saved.place.index, 1);

    let bad = "[Event \"Two\"]\r\n\r\n1. d4 {Ж} *";
    let outcome = service()
        .save(
            &port,
            SaveRequest::in_place(saved.place, bad.into(), Revision::from(3)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(outcome),
        SaveGameError::UnrepresentableCharacter {
            character: 'Ж', ..
        }
    ));
    assert_eq!(port.bytes("legacy.pgn").unwrap(), updated);
}

#[test]
fn changed_elsewhere_asks_then_overwrite_relocates_shifted_game_by_content() {
    let port = FakePort::default();
    let original = b"[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *".to_vec();
    port.insert("games.pgn", original);
    let place = place_for(&port, "games.pgn", 1);
    let changed =
        b"[Event \"X\"]\n\n1. c4 *\n\n[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *"
            .to_vec();
    let changed_stamp = port.insert("games.pgn", changed.clone());
    let pgn = "[Event \"B\"]\n\n1. d4 d5 *".to_owned();
    let outcome = service()
        .save(
            &port,
            SaveRequest::in_place(place.clone(), pgn.clone(), Revision::from(2)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(outcome),
        SaveGameError::ChangedElsewhere(_)
    ));
    assert_eq!(port.bytes("games.pgn").unwrap(), changed);

    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(place, pgn, Revision::from(2)).overwrite_changed(),
            )
            .unwrap(),
    );
    assert_eq!(saved.place.index, 2);
    let updated = port.bytes("games.pgn").unwrap();
    let expected_prefix = b"[Event \"X\"]\n\n1. c4 *\n\n[Event \"A\"]\n\n1. e4 *\n\n";
    assert!(updated.starts_with(expected_prefix));
    assert!(updated.ends_with(b"[Event \"B\"]\n\n1. d4 d5 *"));
    assert_ne!(saved.place.stamp, changed_stamp);
    assert_eq!(saved.place.stamp, port.stamp("games.pgn").unwrap());
}

fn overwrite(port: &FakePort, place: crate::locate_game::FilePlace, pgn: &str) -> SaveOutcome {
    let request = SaveRequest::in_place(place, pgn.to_owned(), Revision::from(2));
    let first = service().save(port, request.clone()).unwrap();
    assert!(matches!(
        expect_decision(first),
        SaveGameError::ChangedElsewhere(_)
    ));
    service().save(port, request.overwrite_changed()).unwrap()
}

#[test]
fn overwrite_replaces_the_same_game_when_another_program_edited_it() {
    let port = FakePort::default();
    port.insert(
        "games.pgn",
        b"[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *".to_vec(),
    );
    let place = place_for(&port, "games.pgn", 1);
    port.insert(
        "games.pgn",
        b"[White \"A\"]\n\n1. e4 e5 *\n\n[White \"B\"]\n\n1. d4 Nf6 *".to_vec(),
    );
    let saved = expect_saved(overwrite(&port, place, "[White \"B\"]\n\n1. d4 d5 *"));
    assert_eq!(saved.place.index, 1);
    assert_eq!(
        port.bytes("games.pgn").unwrap(),
        b"[White \"A\"]\n\n1. e4 e5 *\n\n[White \"B\"]\n\n1. d4 d5 *"
    );
}

#[test]
fn overwrite_replaces_the_only_game_even_with_other_players() {
    let port = FakePort::default();
    port.insert("one.pgn", b"[White \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "one.pgn", 0);
    port.insert("one.pgn", b"[White \"Z\"]\n\n1. c4 *".to_vec());
    expect_saved(overwrite(&port, place, "[White \"A\"]\n\n1. e4 e5 *"));
    assert_eq!(
        port.bytes("one.pgn").unwrap(),
        b"[White \"A\"]\n\n1. e4 e5 *"
    );
}

#[test]
fn overwrite_fills_a_file_another_program_emptied() {
    let port = FakePort::default();
    port.insert("one.pgn", b"[White \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "one.pgn", 0);
    port.insert("one.pgn", Vec::new());
    expect_saved(overwrite(&port, place, "[White \"A\"]\n\n1. e4 e5 *"));
    assert_eq!(
        port.bytes("one.pgn").unwrap(),
        b"[White \"A\"]\n\n1. e4 e5 *"
    );
}

#[test]
fn overwrite_never_replaces_a_game_of_other_players_among_several() {
    for tag in ["White", "Black", "Event", "Site", "Date", "Round"] {
        let port = FakePort::default();
        port.insert(
            "games.pgn",
            format!("[Other \"A\"]\n\n1. e4 *\n\n[{tag} \"B\"]\n\n1. d4 *").into_bytes(),
        );
        let place = place_for(&port, "games.pgn", 1);
        let changed = format!("[Other \"A\"]\n\n1. e4 *\n\n[{tag} \"C\"]\n\n1. c4 *").into_bytes();
        port.insert("games.pgn", changed.clone());
        let outcome = overwrite(&port, place, &format!("[{tag} \"B\"]\n\n1. d4 d5 *"));
        assert!(matches!(
            expect_decision(outcome),
            SaveGameError::GameMissing { index: 1, .. }
        ));
        assert_eq!(port.bytes("games.pgn").unwrap(), changed, "{tag}");
    }
}

#[test]
fn overwrite_does_not_guess_among_several_games_without_players() {
    for players in ["", "[White \"?\"]\n[Black \"\"]\n"] {
        let port = FakePort::default();
        let head = format!("{players}[Event \"E\"]\n\n");
        port.insert(
            "games.pgn",
            format!("{head}1. e4 *\n\n{head}1. d4 *").into_bytes(),
        );
        let place = place_for(&port, "games.pgn", 1);
        port.insert(
            "games.pgn",
            format!("{head}1. e4 *\n\n{head}1. c4 *").into_bytes(),
        );
        let outcome = overwrite(&port, place, &format!("{head}1. d4 d5 *"));
        assert!(matches!(
            expect_decision(outcome),
            SaveGameError::GameMissing { .. }
        ));
    }
}

#[test]
fn vanished_file_reports_conflict_and_overwrite_creates_it() {
    let port = FakePort::default();
    port.insert("gone.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "gone.pgn", 0);
    port.remove("gone.pgn");
    let outcome = service()
        .save(
            &port,
            SaveRequest::in_place(place.clone(), "1. d4 *".into(), Revision::from(1)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(outcome),
        SaveGameError::ChangedElsewhere(_)
    ));
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(place, "1. d4 *".into(), Revision::from(1))
                    .overwrite_changed(),
            )
            .unwrap(),
    );
    assert_eq!(saved.place.index, 0);
    assert_eq!(port.bytes("gone.pgn").unwrap(), b"1. d4 *");
}

fn save_two_tabs(order: [usize; 2]) {
    let port = FakePort::default();
    port.insert(
        "games.pgn",
        b"[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *".to_vec(),
    );
    let places = [
        place_for(&port, "games.pgn", 0),
        place_for(&port, "games.pgn", 1),
    ];
    let texts = [
        "[Event \"A\"]\n\n1. e4 e5 *".to_owned(),
        "[Event \"B\"]\n\n1. d4 d5 *".to_owned(),
    ];
    let service = service();
    for index in order {
        expect_saved(
            service
                .save(
                    &port,
                    SaveRequest::in_place(
                        places[index].clone(),
                        texts[index].clone(),
                        Revision::from(1),
                    ),
                )
                .unwrap(),
        );
    }
    let updated = port.bytes("games.pgn").unwrap();
    let parsed = parse_pgn(std::str::from_utf8(&updated).unwrap());
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].tree, parse_game(&texts[0]).tree);
    assert_eq!(parsed[1].tree, parse_game(&texts[1]).tree);
}

#[test]
fn two_tabs_of_one_file_save_in_both_orders_without_losing_edits() {
    save_two_tabs([0, 1]);
    save_two_tabs([1, 0]);
}

#[test]
fn identical_games_use_nearest_index_and_refuse_an_ambiguous_tie() {
    let port = FakePort::default();
    let text = "[Event \"X\"]\n\n1. e4 *";
    let source = format!("{text}\n\n[Event \"Y\"]\n\n1. d4 *\n\n{text}");
    let source_bytes = source.into_bytes();
    port.insert("dup.pgn", source_bytes.clone());
    let first = place_for(&port, "dup.pgn", 0);
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(
                    first,
                    "[Event \"X\"]\n\n1. e4 e5 *".into(),
                    Revision::from(1),
                ),
            )
            .unwrap(),
    );
    assert_eq!(saved.place.index, 0);
    let updated = port.bytes("dup.pgn").unwrap();
    assert!(
        std::str::from_utf8(&updated)
            .unwrap()
            .ends_with(&format!("\n\n{text}"))
    );

    let port2 = FakePort::default();
    port2.insert("dup.pgn", source_bytes.clone());
    let stamp = port2.stamp("dup.pgn").unwrap();
    let ambiguous = FilePlace {
        path: PathBuf::from("dup.pgn"),
        index: 1,
        key: GameKey::of_text(text),
        stamp,
    };
    let outcome = service()
        .save(
            &port2,
            SaveRequest::in_place(ambiguous, "1. e4 e5 *".into(), Revision::from(1)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(outcome),
        SaveGameError::AmbiguousGame { index: 1, .. }
    ));
    assert_eq!(port2.bytes("dup.pgn").unwrap(), source_bytes);
}

#[test]
fn identical_adjacent_games_replace_the_nearest_one() {
    let port = FakePort::default();
    let text = "[Event \"X\"]\n\n1. e4 *";
    let source = format!("{text}\n\n{text}");
    port.insert("dup.pgn", source.into_bytes());
    let second = place_for(&port, "dup.pgn", 1);
    expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(
                    second,
                    "[Event \"New\"]\n\n1. d4 *".into(),
                    Revision::from(1),
                ),
            )
            .unwrap(),
    );
    let updated = String::from_utf8(port.bytes("dup.pgn").unwrap()).unwrap();
    assert!(updated.starts_with(&format!("{text}\n\n")));
    assert!(updated.ends_with("[Event \"New\"]\n\n1. d4 *"));
}

#[test]
fn missing_game_is_reported_without_writing() {
    let port = FakePort::default();
    port.insert("games.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let stamp = port.stamp("games.pgn").unwrap();
    let place = FilePlace {
        path: PathBuf::from("games.pgn"),
        index: 1,
        key: GameKey::of_text("[Event \"Gone\"]\n\n1. d4 *"),
        stamp,
    };
    let outcome = service()
        .save(
            &port,
            SaveRequest::in_place(place, "1. d4 *".into(), Revision::from(1)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(outcome),
        SaveGameError::GameMissing { index: 1, .. }
    ));
    assert_eq!(
        port.bytes("games.pgn").unwrap(),
        b"[Event \"A\"]\n\n1. e4 *"
    );
}

#[test]
fn empty_file_is_filled_with_one_new_game_in_place() {
    let port = FakePort::default();
    port.insert("empty.pgn", Vec::new());
    let stamp = port.stamp("empty.pgn").unwrap();
    let place = FilePlace {
        path: PathBuf::from("empty.pgn"),
        index: 0,
        key: GameKey::of_text(""),
        stamp,
    };
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(
                    place,
                    "[Event \"New\"]\n\n1. e4 *".into(),
                    Revision::from(1),
                ),
            )
            .unwrap(),
    );
    assert_eq!(
        port.bytes("empty.pgn").unwrap(),
        b"[Event \"New\"]\n\n1. e4 *"
    );
    assert_eq!(
        saved.place.key,
        GameKey::of_text("[Event \"New\"]\n\n1. e4 *")
    );
}

#[test]
fn save_as_creates_refuses_existing_and_replaces_existing() {
    let port = FakePort::default();
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::save_as(
                    PathBuf::from("new.pgn"),
                    "[Event \"A\"]\r\n\r\n1. e4 *".into(),
                    Revision::from(1),
                ),
            )
            .unwrap(),
    );
    assert_eq!(saved.place.index, 0);
    assert_eq!(port.bytes("new.pgn").unwrap(), b"[Event \"A\"]\n\n1. e4 *");
    assert_eq!(port.plans()[0].expectation, PlanExpectation::CreateNew);

    let again = service()
        .save(
            &port,
            SaveRequest::save_as(
                PathBuf::from("new.pgn"),
                "[Event \"B\"]\n\n1. d4 *".into(),
                Revision::from(2),
            ),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(again),
        SaveGameError::AlreadyExists(_)
    ));
    assert_eq!(port.bytes("new.pgn").unwrap(), b"[Event \"A\"]\n\n1. e4 *");

    let replaced = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::save_as(
                    PathBuf::from("new.pgn"),
                    "[Event \"B\"]\n\n1. d4 *".into(),
                    Revision::from(2),
                )
                .with_existing(ExistingTarget::Replace),
            )
            .unwrap(),
    );
    assert_eq!(replaced.place.path, PathBuf::from("new.pgn"));
    assert_eq!(port.bytes("new.pgn").unwrap(), b"[Event \"B\"]\n\n1. d4 *");
}

#[test]
fn append_keeps_existing_bytes_and_appends_with_file_format() {
    let port = FakePort::default();
    let mut original = vec![0xef, 0xbb, 0xbf];
    original.extend_from_slice(b"[Event \"M\xfcller\"]\r\n[White \"A\"]\r\n\r\n1. e4 *\r\n");
    port.insert("games.pgn", original.clone());
    let pgn = "[Event \"Two\"]\n[White \"B\"]\n\n1. d4 d5 *";
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::append(PathBuf::from("games.pgn"), pgn.into(), Revision::from(5)),
            )
            .unwrap(),
    );
    let updated = port.bytes("games.pgn").unwrap();
    assert!(updated.starts_with(&original));
    let appended = &updated[original.len()..];
    assert_eq!(
        appended,
        b"\r\n[Event \"Two\"]\r\n[White \"B\"]\r\n\r\n1. d4 d5 *"
    );
    assert_eq!(saved.place.index, 1);
    assert_eq!(
        saved.place.key,
        GameKey::of_text("[Event \"Two\"]\r\n[White \"B\"]\r\n\r\n1. d4 d5 *")
    );
    let reopened = parse_pgn(&String::from_utf8_lossy(&updated));
    assert_eq!(reopened.len(), 2);
    assert_eq!(reopened[1].tree, parse_game(pgn).tree);
}

#[test]
fn append_to_missing_or_empty_file_creates_one_game() {
    let port = FakePort::default();
    for path in ["missing.pgn", "empty.pgn"] {
        if path == "empty.pgn" {
            port.insert(path, Vec::new());
        }
        let saved = expect_saved(
            service()
                .save(
                    &port,
                    SaveRequest::append(PathBuf::from(path), "1. e4 *".into(), Revision::from(1)),
                )
                .unwrap(),
        );
        assert_eq!(port.bytes(path).unwrap(), b"1. e4 *");
        assert_eq!(saved.place.index, 0);
    }
}

#[test]
fn append_uses_windows_1252_and_reports_unrepresentable_character() {
    let port = FakePort::default();
    port.insert("latin.pgn", b"[Event \"M\xfcller\"]\n\n1. e4 *".to_vec());
    let bad = service()
        .save(
            &port,
            SaveRequest::append(
                PathBuf::from("latin.pgn"),
                "1. d4 {Ж} *".into(),
                Revision::from(1),
            ),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(bad),
        SaveGameError::UnrepresentableCharacter {
            character: 'Ж', ..
        }
    ));
    expect_saved(
        service()
            .save(
                &port,
                SaveRequest::append(
                    PathBuf::from("latin.pgn"),
                    "1. d4 {Über} *".into(),
                    Revision::from(2),
                ),
            )
            .unwrap(),
    );
    assert!(
        port.bytes("latin.pgn")
            .unwrap()
            .windows(1)
            .any(|window| window == b"\xdc")
    );
}

#[test]
fn utf16_files_are_reported_for_in_place_and_append() {
    let port = FakePort::default();
    port.insert("wide.pgn", vec![0xff, 0xfe, b'1', 0]);
    let stamp = port.stamp("wide.pgn").unwrap();
    let place = FilePlace {
        path: PathBuf::from("wide.pgn"),
        index: 0,
        key: GameKey::of_text(""),
        stamp,
    };
    let in_place = service()
        .save(
            &port,
            SaveRequest::in_place(place, "1. e4 *".into(), Revision::from(1)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(in_place),
        SaveGameError::EncodingUnsupported(_)
    ));
    let append = service()
        .save(
            &port,
            SaveRequest::append(
                PathBuf::from("wide.pgn"),
                "1. e4 *".into(),
                Revision::from(1),
            ),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(append),
        SaveGameError::EncodingUnsupported(_)
    ));
}

#[test]
fn read_only_race_and_io_failures_are_distinguished() {
    let port = FakePort::default();
    port.insert("file.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "file.pgn", 0);
    port.mark_readonly("file.pgn");
    let readonly = service()
        .save(
            &port,
            SaveRequest::in_place(place.clone(), "1. d4 *".into(), Revision::from(1)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(readonly),
        SaveGameError::ReadOnly(_)
    ));
    assert_eq!(port.bytes("file.pgn").unwrap(), b"[Event \"A\"]\n\n1. e4 *");

    port.readonly.lock().unwrap().clear();
    port.mark_race("file.pgn");
    let raced = service()
        .save(
            &port,
            SaveRequest::in_place(place.clone(), "1. d4 *".into(), Revision::from(1))
                .overwrite_changed(),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(raced),
        SaveGameError::ChangedElsewhere(_)
    ));

    port.mark_fail_io("file.pgn");
    let error = service()
        .save(
            &port,
            SaveRequest::save_as(
                PathBuf::from("file.pgn"),
                "1. d4 *".into(),
                Revision::from(1),
            ),
        )
        .unwrap_err();
    assert!(matches!(error, SaveGameError::Io { .. }));
    let read_error = reload_game(&port, &place).unwrap_err();
    assert!(matches!(read_error, SaveGameError::Io { .. }));
}

#[test]
fn closing_decision_only_asks_when_something_is_unsaved() {
    assert_eq!(decide_closing(false), CloseDecision::Close);
    assert_eq!(decide_closing(true), CloseDecision::AskToSave);
    assert!(SaveGameError::ReadOnly(PathBuf::from("x")).needs_decision());
    assert!(
        !SaveGameError::Io {
            path: PathBuf::from("x"),
            source: std::io::Error::other("x")
        }
        .needs_decision()
    );
}

#[test]
fn reload_prefers_located_content_then_remembered_index() {
    let port = FakePort::default();
    port.insert(
        "games.pgn",
        b"[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *".to_vec(),
    );
    let place_b = place_for(&port, "games.pgn", 1);
    let changed =
        b"[Event \"X\"]\n\n1. c4 *\n\n[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *"
            .to_vec();
    port.insert("games.pgn", changed);
    let reloaded = reload_game(&port, &place_b).unwrap();
    assert_eq!(reloaded.index, 2);
    assert_eq!(reloaded.tree, parse_game("[Event \"B\"]\n\n1. d4 *").tree);

    let same_index = place_for(&port, "games.pgn", 0);
    let edited =
        b"[Event \"Edited\"]\n\n1. c4 *\n\n[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 d5 *"
            .to_vec();
    port.insert("games.pgn", edited);
    let reloaded_same = reload_game(&port, &same_index).unwrap();
    assert_eq!(reloaded_same.index, 0);
    assert_eq!(
        reloaded_same.tree,
        parse_game("[Event \"Edited\"]\n\n1. c4 *").tree
    );
    port.remove("games.pgn");
    assert!(matches!(
        reload_game(&port, &same_index),
        Err(SaveGameError::GameMissing { .. })
    ));
}

#[test]
fn reload_handles_utf16_empty_and_out_of_range() {
    let port = FakePort::default();
    port.insert("wide.pgn", vec![0xff, 0xfe, b'1', 0]);
    let stamp = port.stamp("wide.pgn").unwrap();
    let place = FilePlace {
        path: PathBuf::from("wide.pgn"),
        index: 0,
        key: GameKey::of_text(""),
        stamp,
    };
    assert!(matches!(
        reload_game(&port, &place),
        Err(SaveGameError::EncodingUnsupported(_))
    ));
    port.insert("empty.pgn", Vec::new());
    let stamp = port.stamp("empty.pgn").unwrap();
    let empty_place = FilePlace {
        path: PathBuf::from("empty.pgn"),
        index: 0,
        key: GameKey::of_text(""),
        stamp,
    };
    assert_eq!(reload_game(&port, &empty_place).unwrap().index, 0);
    port.insert("one.pgn", b"1. e4 *".to_vec());
    let stamp = port.stamp("one.pgn").unwrap();
    let missing = FilePlace {
        path: PathBuf::from("one.pgn"),
        index: 9,
        key: GameKey::of_text("nope"),
        stamp,
    };
    assert!(matches!(
        reload_game(&port, &missing),
        Err(SaveGameError::GameMissing { index: 9, .. })
    ));
}

#[test]
fn auto_save_setting_defaults_true_and_replaces_bad_values() {
    let store = MemoryStore::new();
    let (setting, replaced) = AutoSaveSetting::load(&store);
    assert_eq!(setting, AutoSaveSetting { enabled: true });
    assert!(!replaced);
    AutoSaveSetting { enabled: false }.save(&store).unwrap();
    assert_eq!(store.read(AUTO_SAVE_KEY).as_deref(), Some("false"));
    assert_eq!(
        AutoSaveSetting::load(&store),
        (AutoSaveSetting { enabled: false }, false)
    );
    store.write(AUTO_SAVE_KEY, "not a bool").unwrap();
    assert_eq!(
        AutoSaveSetting::load(&store),
        (AutoSaveSetting::default(), true)
    );
}

#[test]
fn auto_save_debounce_marks_once_with_a_bounded_maximum_wait() {
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    assert!(!auto.is_pending());
    auto.schedule(Duration::from_millis(0));
    auto.schedule(Duration::from_millis(50));
    assert!(auto.is_pending());
    assert!(!auto.take_due(Duration::from_millis(99)));
    assert!(auto.take_due(Duration::from_millis(100)));
    assert!(!auto.is_pending());
    assert!(!auto.take_due(Duration::from_millis(200)));
}

#[test]
fn auto_save_disable_and_cancel_drop_pending_work() {
    let store = MemoryStore::new();
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    auto.schedule(Duration::from_millis(0));
    auto.set_enabled(false);
    assert!(!auto.is_pending());
    assert_eq!(auto.setting(), AutoSaveSetting { enabled: false });
    assert!(AutoSaveSetting::load(&store).0.enabled);
    auto.set_enabled(true);
    assert!(auto.setting().enabled);
    auto.schedule(Duration::from_millis(0));
    auto.cancel();
    assert!(!auto.is_pending());
    assert!(!auto.take_due(Duration::from_secs(10)));
}

struct AutoDriver<'a> {
    service: &'a SaveService,
    port: &'a FakePort,
}

impl AutoDriver<'_> {
    fn drive(
        &self,
        auto: &mut AutoSave,
        now: Duration,
        request: SaveRequest,
    ) -> Option<AutoSaveEvent> {
        let request = auto.take_save_request(now, || Some(request))?;
        let result = request.run(self.service, self.port);
        Some(auto.take_result(result))
    }
}

fn current_request(tabs: &Tabs, id: TabId) -> Option<SaveRequest> {
    let game = tabs.tab(id)?.content().as_game()?;
    let place = match game.origin() {
        GameOrigin::File(place) => place.clone(),
        _ => return None,
    };
    Some(SaveRequest::in_place(place, game.pgn(), game.revision()))
}

#[test]
fn auto_save_runs_due_request_through_shared_service() {
    let port = FakePort::default();
    port.insert("games.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "games.pgn", 0);
    let request = SaveRequest::in_place(
        place,
        "[Event \"A\"]\n\n1. e4 e5 *".into(),
        Revision::from(7),
    );
    let service = service();
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    auto.schedule(Duration::from_millis(0));
    assert!(
        auto.take_save_request(Duration::from_millis(99), || Some(request.clone()))
            .is_none()
    );
    let request = auto
        .take_save_request(Duration::from_millis(100), || Some(request))
        .unwrap();
    let event = auto.take_result(request.run(&service, &port));
    let AutoSaveEvent::Saved(saved) = event else {
        panic!("expected saved");
    };
    assert_eq!(saved.revision, Revision::from(7));
    assert!(port.bytes("games.pgn").unwrap().ends_with(b"1. e4 e5 *"));
}

fn auto_conflict_fixture() -> (FakePort, SaveService, AutoSave, SaveRequest, SavedGame) {
    let port = FakePort::default();
    port.insert("games.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "games.pgn", 0);
    let request = SaveRequest::in_place(
        place,
        "[Event \"A\"]\n\n1. e4 e5 *".into(),
        Revision::from(7),
    );
    let service = service();
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    auto.schedule(Duration::from_millis(0));
    let event = AutoDriver {
        service: &service,
        port: &port,
    }
    .drive(&mut auto, Duration::from_millis(100), request.clone())
    .unwrap();
    let AutoSaveEvent::Saved(first_saved) = event else {
        panic!("expected saved");
    };
    let external = b"[Event \"A\"]\n\n1. e4 e5 *\n\n[Event \"X\"]\n\n1. c4 *".to_vec();
    port.insert("games.pgn", external);
    (port, service, auto, request, first_saved)
}

#[test]
fn auto_save_pauses_on_conflict() {
    let (port, service, mut auto, first_request, first_saved) = auto_conflict_fixture();
    let request = SaveRequest::in_place(
        first_saved.place,
        "[Event \"A\"]\n\n1. d4 *".into(),
        Revision::from(8),
    );
    let _ = first_request;
    auto.schedule(Duration::from_millis(200));
    let conflict = AutoDriver {
        service: &service,
        port: &port,
    }
    .drive(&mut auto, Duration::from_millis(300), request)
    .unwrap();
    assert!(matches!(
        conflict,
        AutoSaveEvent::NeedsDecision { revision, error: SaveGameError::ChangedElsewhere(_) }
            if revision == Revision::from(8)
    ));
    assert!(auto.is_paused());
}

#[test]
fn auto_save_resume_runs_an_overwrite_after_the_user_resolves() {
    let (port, service, mut auto, first_request, first_saved) = auto_conflict_fixture();
    let conflicting = SaveRequest::in_place(
        first_saved.place.clone(),
        "[Event \"A\"]\n\n1. d4 *".into(),
        Revision::from(8),
    );
    let _ = first_request;
    auto.schedule(Duration::from_millis(200));
    assert!(
        AutoDriver {
            service: &service,
            port: &port
        }
        .drive(&mut auto, Duration::from_millis(300), conflicting)
        .is_some()
    );
    let overwrite = SaveRequest::in_place(first_saved.place, "1. c4 *".into(), Revision::from(9))
        .overwrite_changed();
    auto.schedule(Duration::from_millis(310));
    assert!(
        AutoDriver {
            service: &service,
            port: &port
        }
        .drive(&mut auto, Duration::from_millis(1000), overwrite.clone())
        .is_none()
    );
    auto.resume();
    assert!(!auto.is_paused());
    let event = AutoDriver {
        service: &service,
        port: &port,
    }
    .drive(&mut auto, Duration::from_millis(1000), overwrite)
    .unwrap();
    assert!(matches!(event, AutoSaveEvent::Saved(saved) if saved.revision == Revision::from(9)));
}

#[test]
fn auto_save_io_failure_pauses_until_resolved() {
    let store = MemoryStore::new();
    let port = FakePort::default();
    let service = service();
    port.mark_fail_write_only("fail.pgn");
    let (mut auto, replaced) = AutoSave::load(&store);
    assert!(!replaced);
    assert!(auto.setting().enabled);
    auto.schedule(Duration::from_secs(0));
    let request = SaveRequest::save_as(
        PathBuf::from("fail.pgn"),
        "1. e4 *".into(),
        Revision::from(1),
    );
    let event = AutoDriver {
        service: &service,
        port: &port,
    }
    .drive(&mut auto, Duration::from_secs(5), request)
    .unwrap();
    assert!(matches!(
        event,
        AutoSaveEvent::Failed { revision, error: SaveGameError::Io { .. } }
            if revision == Revision::from(1)
    ));
    assert!(auto.is_paused());
}

#[test]
fn auto_save_builds_the_request_from_the_current_game_when_due() {
    let port = FakePort::default();
    port.insert("games.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "games.pgn", 0);
    let opened = OpenedGame {
        index: 0,
        tree: parse_game("[Event \"A\"]\n\n1. e4 *").tree,
        notes: Vec::new(),
        place,
    };
    let mut tabs = Tabs::new();
    tabs.clear();
    let mut game = EditedGame::from_opened(opened);
    game.set_comment(game.selected(), "edited").unwrap();
    let id = tabs.open(TabContent::game(game));
    let service = service();
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    auto.schedule(Duration::from_millis(0));
    let manual = current_request(&tabs, id).unwrap();
    let saved = expect_saved(service.save(&port, manual).unwrap());
    let revision = {
        let game = tabs
            .tab_mut(id)
            .unwrap()
            .content_mut()
            .as_game_mut()
            .unwrap();
        game.set_origin(GameOrigin::File(saved.place));
        game.mark_saved(saved.revision);
        game.revision()
    };
    let request = auto
        .take_save_request(Duration::from_millis(100), || current_request(&tabs, id))
        .unwrap();
    let event = auto.take_result(request.run(&service, &port));
    assert!(matches!(event, AutoSaveEvent::Saved(saved) if saved.revision == revision));
}

#[test]
fn file_saved_before_the_session_adopts_the_new_key_when_content_matches() {
    let port = FakePort::default();
    port.insert("crash.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let old_place = place_for(&port, "crash.pgn", 0);
    let edited = "[Event \"A\"]\n\n1. e4 e5 *";
    port.insert("crash.pgn", edited.as_bytes().to_vec());
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(old_place, edited.into(), Revision::from(2)),
            )
            .unwrap(),
    );
    assert_eq!(saved.place.index, 0);
    assert_eq!(saved.place.key, GameKey::of_text(edited));
    assert_eq!(port.bytes("crash.pgn").unwrap(), edited.as_bytes());
}

#[test]
fn missing_key_with_matching_tree_and_current_stamp_is_adopted() {
    let port = FakePort::default();
    let text = "[Event \"A\"]\n\n1. e4 e5 *";
    let stamp = port.insert("same.pgn", text.as_bytes().to_vec());
    let place = FilePlace {
        path: PathBuf::from("same.pgn"),
        index: 0,
        key: GameKey::of_text("[Event \"A\"]\n\n1. e4 *"),
        stamp,
    };
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(place, text.into(), Revision::from(1)),
            )
            .unwrap(),
    );
    assert_eq!(saved.place.key, GameKey::of_text(text));
}

#[test]
fn user_can_convert_a_windows_1252_file_to_utf8_in_place() {
    let port = FakePort::default();
    let original =
        b"[Event \"M\xfcller\"]\r\n\r\n1. e4 *\r\n\r\n[Event \"Two\"]\r\n\r\n1. d4 *".to_vec();
    port.insert("legacy.pgn", original);
    let place = place_for(&port, "legacy.pgn", 1);
    let request = SaveRequest::in_place(
        place,
        "[Event \"Two\"]\r\n\r\n1. d4 {\u{416}} *".into(),
        Revision::from(1),
    );
    let refused = service().save(&port, request.clone()).unwrap();
    assert!(matches!(
        expect_decision(refused),
        SaveGameError::UnrepresentableCharacter {
            character: '\u{416}',
            ..
        }
    ));
    expect_saved(service().save(&port, request.convert_to_utf8()).unwrap());
    let bytes = port.bytes("legacy.pgn").unwrap();
    let file = FileText::decode(std::path::Path::new("legacy.pgn"), bytes, stamp_for(&[])).unwrap();
    assert_eq!(file.encoding(), crate::locate_game::TextEncoding::Utf8);
    assert!(file.text().contains("Müller"));
    assert!(file.text().contains("Ж"));
    let parsed = parse_pgn(file.text());
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].tree.tags()[0].value, "Müller");
}

#[test]
fn user_can_convert_a_windows_1252_file_to_utf8_on_append() {
    let port = FakePort::default();
    port.insert("latin.pgn", b"[Event \"M\xfcller\"]\n\n1. e4 *".to_vec());
    let request = SaveRequest::append(
        PathBuf::from("latin.pgn"),
        "1. d4 {Ж} *".into(),
        Revision::from(2),
    );
    let refused = service().save(&port, request.clone()).unwrap();
    assert!(matches!(
        expect_decision(refused),
        SaveGameError::UnrepresentableCharacter { .. }
    ));
    expect_saved(service().save(&port, request.convert_to_utf8()).unwrap());
    let file = FileText::decode(
        std::path::Path::new("latin.pgn"),
        port.bytes("latin.pgn").unwrap(),
        stamp_for(&[]),
    )
    .unwrap();
    assert_eq!(file.encoding(), crate::locate_game::TextEncoding::Utf8);
    assert!(file.text().contains("Müller"));
    assert!(file.text().contains("Ж"));
}

struct ParallelSave<'a> {
    port: &'a FakePort,
    service: &'a SaveService,
    barrier: &'a std::sync::Barrier,
}

impl ParallelSave<'_> {
    fn run(&self, place: FilePlace, pgn: &str) -> SavedGame {
        self.barrier.wait();
        expect_saved(
            self.service
                .save(
                    self.port,
                    SaveRequest::in_place(place, pgn.into(), Revision::from(1)),
                )
                .unwrap(),
        )
    }
}

#[test]
fn concurrent_saves_of_one_file_are_serialized_and_keep_both_edits() {
    let port = FakePort::default();
    port.insert(
        "games.pgn",
        b"[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *".to_vec(),
    );
    let place_a = place_for(&port, "games.pgn", 0);
    let place_b = place_for(&port, "games.pgn", 1);
    let service = service();
    let barrier = std::sync::Barrier::new(2);
    let parallel = ParallelSave {
        port: &port,
        service: &service,
        barrier: &barrier,
    };
    thread::scope(|scope| {
        scope.spawn(|| {
            parallel.run(place_a, "[Event \"A\"]\n\n1. e4 e5 *");
        });
        scope.spawn(|| {
            parallel.run(place_b, "[Event \"B\"]\n\n1. d4 d5 *");
        });
    });
    assert_eq!(port.max_active.load(Ordering::SeqCst), 1);
    let updated = String::from_utf8(port.bytes("games.pgn").unwrap()).unwrap();
    assert!(updated.contains("1. e4 e5"));
    assert!(updated.contains("1. d4 d5"));
}

#[test]
fn save_finishing_after_further_edits_reports_only_its_own_revision() {
    let port = FakePort::default();
    port.insert("g.pgn", b"1. e4 *".to_vec());
    let place = place_for(&port, "g.pgn", 0);
    let saved = expect_saved(
        service()
            .save(
                &port,
                SaveRequest::in_place(place, "1. e4 e5 *".into(), Revision::from(4)),
            )
            .unwrap(),
    );
    assert_eq!(saved.revision, Revision::from(4));
    assert_ne!(saved.revision, Revision::from(5));
}

#[test]
fn locate_on_empty_file_with_other_key_is_missing_and_with_existing_option_is_unused() {
    let port = FakePort::default();
    port.insert("empty.pgn", Vec::new());
    let stamp = port.stamp("empty.pgn").unwrap();
    let place = FilePlace {
        path: PathBuf::from("empty.pgn"),
        index: 1,
        key: GameKey::of_text("1. e4 *"),
        stamp,
    };
    let outcome = service()
        .save(
            &port,
            SaveRequest::in_place(place, "1. e4 *".into(), Revision::from(1)),
        )
        .unwrap();
    assert!(matches!(
        expect_decision(outcome),
        SaveGameError::ChangedElsewhere(_) | SaveGameError::GameMissing { .. }
    ));
    let request = SaveRequest::in_place(
        FilePlace {
            path: PathBuf::from("x.pgn"),
            index: 0,
            key: GameKey::of_text(""),
            stamp,
        },
        "1. d4 *".into(),
        Revision::from(1),
    )
    .with_existing(ExistingTarget::Replace);
    assert!(matches!(request.target, SaveTarget::InPlace { .. }));
}

#[test]
fn save_service_reports_write_io_errors_and_recovers_poisoned_locks() {
    let port = FakePort::default();
    port.mark_fail_write_only("new.pgn");
    let error = service()
        .save(
            &port,
            SaveRequest::save_as(
                PathBuf::from("new.pgn"),
                "1. e4 *".into(),
                Revision::from(1),
            ),
        )
        .unwrap_err();
    assert!(matches!(error, SaveGameError::Io { .. }));

    let service = service();
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _known = service.known.lock().unwrap();
        panic!("poison known");
    }));
    assert!(poisoned.is_err());
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _locks = service.locks.lock().unwrap();
        panic!("poison locks");
    }));
    assert!(poisoned.is_err());
    let saved = expect_saved(
        service
            .save(
                &port,
                SaveRequest::save_as(PathBuf::from("ok.pgn"), "1. e4 *".into(), Revision::from(2)),
            )
            .unwrap(),
    );
    assert_eq!(saved.place.path, PathBuf::from("ok.pgn"));
}

#[test]
fn open_error_maps_out_of_range_and_other_open_errors() {
    let missing = super::run_save::open_error(
        Path::new("x.pgn"),
        &crate::locate_game::LocateGameError::GameOutOfRange { index: 2, count: 1 },
    );
    assert!(matches!(
        missing,
        SaveGameError::GameMissing { index: 2, .. }
    ));
    let other = super::run_save::open_error(
        Path::new("x.pgn"),
        &crate::locate_game::LocateGameError::Utf16(PathBuf::from("x.pgn")),
    );
    assert!(matches!(other, SaveGameError::EncodingUnsupported(_)));
}

#[test]
fn auto_save_io_does_not_run_on_the_calling_thread() {
    let port = FakePort::default();
    port.insert("games.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "games.pgn", 0);
    let service = service();
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    auto.schedule(Duration::from_millis(0));
    let request = SaveRequest::in_place(
        place,
        "[Event \"A\"]\n\n1. e4 e5 *".into(),
        Revision::from(7),
    );
    let request = auto
        .take_save_request(Duration::from_millis(100), || Some(request))
        .unwrap();
    let main = thread::current().id();
    let result =
        thread::scope(|scope| scope.spawn(|| request.run(&service, &port)).join().unwrap());
    let event = auto.take_result(result);
    assert!(matches!(event, AutoSaveEvent::Saved(_)));
    assert_ne!(*port.write_thread.lock().unwrap(), Some(main));
}

fn auto_edit_tabs() -> (FakePort, Tabs, TabId, AutoSave) {
    let port = FakePort::default();
    port.insert("games.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "games.pgn", 0);
    let opened = OpenedGame {
        index: 0,
        tree: parse_game("[Event \"A\"]\n\n1. e4 *").tree,
        notes: Vec::new(),
        place,
    };
    let mut tabs = Tabs::new();
    tabs.clear();
    let id = tabs.open(TabContent::game(EditedGame::from_opened(opened)));
    let auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    (port, tabs, id, auto)
}

fn edit_comment(tabs: &mut Tabs, id: TabId, text: &str) {
    let game = tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    game.set_comment(game.selected(), text).unwrap();
}

#[test]
fn auto_save_change_during_a_write_keeps_newer_work_unsaved_until_it_is_saved() {
    let (port, mut tabs, id, mut auto) = auto_edit_tabs();
    let service = service();
    edit_comment(&mut tabs, id, "first");
    auto.schedule(Duration::from_millis(0));
    let first = auto
        .take_save_request(Duration::from_millis(100), || current_request(&tabs, id))
        .unwrap();
    assert_eq!(first.request().revision, Revision::from(1));
    edit_comment(&mut tabs, id, "second");
    auto.schedule(Duration::from_millis(100));
    let result = first.run(&service, &port);
    let AutoSaveEvent::Saved(saved) = auto.take_result(result) else {
        panic!("expected saved");
    };
    tabs.apply_saved(id, &saved.update());
    let game = tabs.tab(id).unwrap().content().as_game().unwrap();
    assert!(game.is_unsaved());
    assert_eq!(game.saved_revision(), Some(Revision::from(1)));
    assert!(
        auto.take_save_request(Duration::from_millis(199), || current_request(&tabs, id))
            .is_none()
    );
    let second = auto
        .take_save_request(Duration::from_millis(200), || current_request(&tabs, id))
        .unwrap();
    assert_eq!(second.request().revision, Revision::from(2));
    let result = second.run(&service, &port);
    let AutoSaveEvent::Saved(saved) = auto.take_result(result) else {
        panic!("expected saved");
    };
    tabs.apply_saved(id, &saved.update());
    let game = tabs.tab(id).unwrap().content().as_game().unwrap();
    assert!(!game.is_unsaved());
    assert_eq!(game.saved_revision(), Some(Revision::from(2)));
    let text = String::from_utf8(port.bytes("games.pgn").unwrap()).unwrap();
    assert!(text.contains("second"));
}

#[test]
fn sendable_auto_save_requests_and_results_are_send() {
    fn assert_send<T: Send>() {}
    assert_send::<AutoSaveRequest>();
    assert_send::<AutoSaveResult>();
}

#[test]
fn auto_save_disabled_schedule_does_nothing_and_result_reports_its_revision() {
    let store = MemoryStore::new();
    let mut disabled = AutoSave::load(&store).0;
    disabled.set_enabled(false);
    disabled.schedule(Duration::from_millis(0));
    assert!(!disabled.is_pending());
    let port = FakePort::default();
    port.insert("games.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    let place = place_for(&port, "games.pgn", 0);
    let request = SaveRequest::in_place(
        place,
        "[Event \"A\"]\n\n1. e4 e5 *".into(),
        Revision::from(7),
    );
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(10));
    auto.schedule(Duration::from_millis(0));
    let request = auto
        .take_save_request(Duration::from_millis(10), || Some(request))
        .unwrap();
    let result = request.run(&service(), &port);
    assert_eq!(result.revision(), Revision::from(7));
    assert!(
        matches!(auto.take_result(result), AutoSaveEvent::Saved(saved) if saved.revision == Revision::from(7))
    );
}

#[test]
fn auto_save_deadline_and_due_follow_schedule_and_enabled_state() {
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    assert_eq!(auto.deadline(), None);
    assert!(!auto.is_due(Duration::from_secs(1)));
    auto.schedule(Duration::from_millis(20));
    assert_eq!(auto.deadline(), Some(Duration::from_millis(120)));
    assert!(!auto.is_due(Duration::from_millis(119)));
    assert!(auto.is_due(Duration::from_millis(120)));
    auto.set_enabled(false);
    assert_eq!(auto.deadline(), None);
    assert!(!auto.is_due(Duration::from_millis(500)));
}

#[test]
fn auto_save_pause_suspends_deadline_and_resume_restores_it() {
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
    auto.schedule(Duration::from_millis(20));
    auto.pause();
    assert!(auto.is_paused());
    assert_eq!(auto.deadline(), None);
    assert!(!auto.is_due(Duration::from_millis(500)));
    auto.resume();
    assert_eq!(auto.deadline(), Some(Duration::from_millis(120)));
}

#[test]
fn auto_save_due_request_build_returning_none_clears_the_deadline() {
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(10));
    auto.schedule(Duration::from_millis(0));
    assert!(
        auto.take_save_request(Duration::from_millis(10), || None)
            .is_none()
    );
    assert!(!auto.is_pending());
}

#[test]
fn write_order_rises_across_different_files_of_one_save_service() {
    let port = FakePort::default();
    port.insert("a.pgn", b"[Event \"A\"]\n\n1. e4 *".to_vec());
    port.insert("b.pgn", b"[Event \"B\"]\n\n1. d4 *".to_vec());
    let service = service();
    let first = expect_saved(
        service
            .save(
                &port,
                SaveRequest::in_place(
                    place_for(&port, "a.pgn", 0),
                    "[Event \"A\"]\n\n1. e4 e5 *".into(),
                    Revision::from(1),
                ),
            )
            .unwrap(),
    );
    let second = expect_saved(
        service
            .save(
                &port,
                SaveRequest::in_place(
                    place_for(&port, "a.pgn", 0),
                    "[Event \"A\"]\n\n1. e4 e5 2. Nf3 *".into(),
                    Revision::from(2),
                ),
            )
            .unwrap(),
    );
    let other = expect_saved(
        service
            .save(
                &port,
                SaveRequest::save_as(
                    PathBuf::from("c.pgn"),
                    "[Event \"C\"]\n\n1. c4 *".into(),
                    Revision::from(1),
                ),
            )
            .unwrap(),
    );
    assert_eq!(first.order, crate::locate_game::WriteOrder::new(1));
    assert_eq!(second.order, crate::locate_game::WriteOrder::new(2));
    assert_eq!(other.order, crate::locate_game::WriteOrder::new(3));
}
