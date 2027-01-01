use std::fs;
use std::path::{Path, PathBuf};

use kingfisher_app::practice_openings::{
    OpenedRepertoire, PracticeError, PracticeNotice, PracticeSession, PracticeStore, PracticeTime,
    ProgressLoad, Repertoire, RepertoireProgress, RepertoireRef, ReviewGrade, SessionOptions,
    Timestamp,
};
use kingfisher_domain::practice_openings::schedule_review::Timestamp as DomainTimestamp;
use serde_json::Value;
use shakmaty::Color;
use tempfile::tempdir;

use super::FilePracticeStore;

const T0: Timestamp = DomainTimestamp(1_000_000);

fn reference<'a>(path: &'a Path, pgn: &'a str, color: Color) -> RepertoireRef<'a> {
    RepertoireRef { path, pgn, color }
}

fn load_white(
    store: &FilePracticeStore,
    path: &Path,
    pgn: &str,
    keys: &[kingfisher_app::practice_openings::PositionKey],
) -> Result<ProgressLoad, PracticeError> {
    store.load_progress(reference(path, pgn, Color::White), keys)
}

fn save_white(
    store: &FilePracticeStore,
    path: &Path,
    pgn: &str,
    progress: &RepertoireProgress,
) -> Result<(), PracticeError> {
    store.save_progress(reference(path, pgn, Color::White), progress)
}

fn write_pgn(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

fn open(path: &Path, color: Color, store: &FilePracticeStore) -> OpenedRepertoire {
    OpenedRepertoire::open(path, color, store, PracticeTime::utc(T0)).unwrap()
}

fn save_reviewed(store: &FilePracticeStore, pgn_path: &Path) -> OpenedRepertoire {
    let opened = open(pgn_path, Color::White, store);
    let mut session = opened.start_session(SessionOptions::default(), PracticeTime::utc(T0));
    let key = session.current().unwrap().key;
    let expected = opened.repertoire.card(&key).unwrap().expected[0].chess_move;
    session.answer(&expected, PracticeTime::utc(T0)).unwrap();
    let due = session.progress().card(&key).unwrap().review.due;
    let mut second = PracticeSession::start(
        opened.repertoire.clone(),
        session.progress().clone(),
        SessionOptions::default(),
        PracticeTime::utc(due),
    );
    let current = second.current().unwrap();
    assert_eq!(current.key, key);
    second.answer(&expected, PracticeTime::utc(due)).unwrap();
    opened.save_progress(store, second.progress()).unwrap();
    open(pgn_path, Color::White, store)
}

fn reviewed_cards(opened: &OpenedRepertoire) -> usize {
    opened
        .progress
        .cards
        .values()
        .filter(|progress| progress.reviews > 0)
        .count()
}

fn learned_count(opened: &OpenedRepertoire) -> usize {
    opened
        .progress
        .stats(
            &opened.repertoire,
            PracticeTime::utc(T0),
            kingfisher_app::practice_openings::DailyLimit::default(),
        )
        .learned
}

#[test]
fn read_repertoire_decodes_text_and_reports_file_failures() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    assert_eq!(store.profile_dir(), dir.path().join("profile"));
    let utf8 = write_pgn(dir.path(), "u.pgn", "1. e4 {Überraschung} *");
    assert!(
        store
            .read_repertoire(&utf8)
            .unwrap()
            .contains("Überraschung")
    );
    let legacy = dir.path().join("legacy.pgn");
    fs::write(&legacy, [0x80_u8]).unwrap();
    assert_eq!(store.read_repertoire(&legacy).unwrap(), "€");
    let missing = dir.path().join("missing.pgn");
    assert!(matches!(
        store.read_repertoire(&missing),
        Err(PracticeError::Read { .. })
    ));
    assert!(matches!(
        store.read_repertoire(dir.path()),
        Err(PracticeError::Read { .. })
    ));
}

#[test]
fn saving_creates_the_profile_folder_and_open_reads_it_back() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("nested").join("profile");
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 e5 2. Nf3 *");
    let opened = open(&pgn_path, Color::White, &store);
    assert!(opened.notice.is_none());
    assert_eq!(opened.repertoire.cards().len(), 2);
    let mut session = opened.start_session(SessionOptions::default(), PracticeTime::utc(T0));
    let key = session.current().unwrap().key;
    let expected = opened.repertoire.card(&key).unwrap().expected[0].chess_move;
    session.answer(&expected, PracticeTime::utc(T0)).unwrap();
    opened.save_progress(&store, session.progress()).unwrap();
    let file = store.progress_path(&pgn_path, Color::White);
    assert_eq!(
        fs::read_dir(&profile)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>(),
        vec![file.clone()]
    );
    let json: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["version"], Value::from(1_u64));
    assert_eq!(json["color"], Value::from("white"));
    assert_eq!(
        json["source"],
        Value::from(pgn_path.to_string_lossy().as_ref())
    );
    assert!(json.get("content").and_then(Value::as_str).is_some());
    let reopened = open(&pgn_path, Color::White, &store);
    assert_eq!(reopened.progress.card(&key).unwrap().reviews, 1);
    assert_eq!(learned_count(&reopened), 0);
}

#[test]
fn unreadable_progress_is_moved_aside_reported_and_numbered() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let target = store.progress_path(&pgn_path, Color::White);
    let earlier = profile.join(format!(
        "{}.unreadable-1",
        target.file_name().unwrap().to_string_lossy()
    ));
    fs::write(&earlier, "earlier").unwrap();
    fs::write(&target, "not json").unwrap();
    let opened = open(&pgn_path, Color::White, &store);
    let backup = profile.join(format!(
        "{}.unreadable-2",
        target.file_name().unwrap().to_string_lossy()
    ));
    assert_eq!(
        opened.notice,
        Some(PracticeNotice::UnreadableFile {
            path: target.clone(),
            backup: backup.clone(),
        })
    );
    assert!(!target.exists());
    assert_eq!(fs::read_to_string(&backup).unwrap(), "not json");
    assert_eq!(fs::read_to_string(&earlier).unwrap(), "earlier");
}

#[test]
fn every_malformed_progress_shape_is_kept_aside_and_reported() {
    let cases = [
        "[]",
        "{}",
        r#"{"version":"one"}"#,
        r#"{"version":0}"#,
        r#"{"version":1}"#,
        r#"{"version":1,"source":"x","color":"white","content":"x","progress":[]}"#,
        r#"{"version":1,"source":"x","color":"green","content":"x","progress":{"cards":{},"daily":{"day":0,"count":0}}}"#,
    ];
    for content in cases {
        let dir = tempdir().unwrap();
        let profile = dir.path().join("profile");
        fs::create_dir_all(&profile).unwrap();
        let store = FilePracticeStore::new(&profile);
        let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
        let target = store.progress_path(&pgn_path, Color::White);
        fs::write(&target, content).unwrap();
        let opened = open(&pgn_path, Color::White, &store);
        let backup = profile.join(format!(
            "{}.unreadable-1",
            target.file_name().unwrap().to_string_lossy()
        ));
        assert_eq!(
            opened.notice,
            Some(PracticeNotice::UnreadableFile {
                path: target,
                backup: backup.clone(),
            }),
            "{content}"
        );
        assert_eq!(fs::read_to_string(backup).unwrap(), content);
    }
}

#[test]
fn newer_progress_file_is_left_untouched_and_reported() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let target = store.progress_path(&pgn_path, Color::White);
    let original = r#"{"version":99,"future":true}"#;
    fs::write(&target, original).unwrap();
    let opened = open(&pgn_path, Color::White, &store);
    assert_eq!(
        opened.notice,
        Some(PracticeNotice::NewerVersion {
            path: target.clone(),
            version: 99,
        })
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), original);
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
    let mut session = opened.start_session(SessionOptions::default(), PracticeTime::utc(T0));
    let key = session.current().unwrap().key;
    let expected = opened.repertoire.card(&key).unwrap().expected[0].chess_move;
    session.answer(&expected, PracticeTime::utc(T0)).unwrap();
    opened.save_progress(&store, session.progress()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), original);
    let direct = save_white(&store, &pgn_path, "1. e4 *", session.progress());
    assert!(direct.is_ok());
    assert_eq!(fs::read_to_string(&target).unwrap(), original);
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
}

#[test]
fn pgn_edits_keep_progress_of_unchanged_positions_and_truncation_keeps_it() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let pgn_path = write_pgn(
        dir.path(),
        "rep.pgn",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 *",
    );
    let opened = save_reviewed(&store, &pgn_path);
    let root = opened.repertoire.cards()[0].key.clone();
    assert_eq!(learned_count(&opened), 1);
    fs::write(&pgn_path, "1. e4 *").unwrap();
    let shortened = open(&pgn_path, Color::White, &store);
    assert_eq!(shortened.repertoire.cards().len(), 1);
    assert!(shortened.progress.card(&root).is_some());
    assert_eq!(learned_count(&shortened), 1);
    fs::write(&pgn_path, "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 *").unwrap();
    let restored = open(&pgn_path, Color::White, &store);
    assert_eq!(restored.repertoire.cards().len(), 4);
    assert_eq!(learned_count(&restored), 1);
    assert_eq!(restored.progress.cards.len(), 4);
}

#[test]
fn each_colour_and_path_has_its_own_progress_file() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let pgn_path = write_pgn(
        dir.path(),
        "rep.pgn",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 *",
    );
    let white = open(&pgn_path, Color::White, &store);
    let mut white_session = white.start_session(SessionOptions::default(), PracticeTime::utc(T0));
    while let Some(view) = white_session.current() {
        let expected = white.repertoire.card(&view.key).unwrap().expected[0].chess_move;
        white_session
            .answer(&expected, PracticeTime::utc(T0))
            .unwrap();
    }
    white
        .save_progress(&store, white_session.progress())
        .unwrap();
    let black = open(&pgn_path, Color::Black, &store);
    let black_file = store.progress_path(&pgn_path, Color::Black);
    let white_file = store.progress_path(&pgn_path, Color::White);
    assert_ne!(black_file, white_file);
    assert_eq!(learned_count(&black), 0);
    let mut black_session = black.start_session(SessionOptions::default(), PracticeTime::utc(T0));
    while let Some(view) = black_session.current() {
        let expected = black.repertoire.card(&view.key).unwrap().expected[0].chess_move;
        black_session
            .answer(&expected, PracticeTime::utc(T0))
            .unwrap();
    }
    black
        .save_progress(&store, black_session.progress())
        .unwrap();
    let white_again = open(&pgn_path, Color::White, &store);
    assert_eq!(reviewed_cards(&white_again), 4);
    let black_again = open(&pgn_path, Color::Black, &store);
    assert!(reviewed_cards(&black_again) > 0);
}

#[test]
fn a_new_repertoire_does_not_adopt_progress_of_an_existing_other_file() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let first_path = write_pgn(
        dir.path(),
        "a.pgn",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 *",
    );
    let second_path = write_pgn(dir.path(), "b.pgn", "1. d4 d5 2. c4 e6 3. Nc3 *");
    let first = open(&first_path, Color::White, &store);
    let mut session = first.start_session(SessionOptions::default(), PracticeTime::utc(T0));
    while let Some(view) = session.current() {
        let expected = first.repertoire.card(&view.key).unwrap().expected[0].chess_move;
        session.answer(&expected, PracticeTime::utc(T0)).unwrap();
    }
    first.save_progress(&store, session.progress()).unwrap();
    let before = reviewed_cards(&open(&first_path, Color::White, &store));
    assert_eq!(before, 4);
    let second = open(&second_path, Color::White, &store);
    assert_eq!(reviewed_cards(&second), 0);
    second.save_progress(&store, &second.progress).unwrap();
    assert_eq!(
        reviewed_cards(&open(&first_path, Color::White, &store)),
        before
    );
}

#[test]
fn renamed_pgn_follows_content_and_large_overlap_but_not_small_overlap() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let original = write_pgn(
        dir.path(),
        "a.pgn",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 *",
    );
    let opened = save_reviewed(&store, &original);
    let root = opened.repertoire.cards()[0].key.clone();
    let first_file = store.progress_path(&original, Color::White);
    let renamed = dir.path().join("b.pgn");
    fs::rename(&original, &renamed).unwrap();
    let moved = open(&renamed, Color::White, &store);
    assert_eq!(moved.progress.card(&root).unwrap().reviews, 2);
    let second_file = store.progress_path(&renamed, Color::White);
    assert!(second_file.exists());
    assert!(first_file.exists());

    fs::remove_file(&renamed).unwrap();
    let subset = write_pgn(dir.path(), "c.pgn", "1. e4 e5 2. Nf3 *");
    let adopted = open(&subset, Color::White, &store);
    assert_eq!(adopted.progress.card(&root).unwrap().reviews, 2);
    let third_file = store.progress_path(&subset, Color::White);
    assert!(third_file.exists());
    assert!(second_file.exists());

    fs::remove_file(&subset).unwrap();
    let small = write_pgn(dir.path(), "d.pgn", "1. d4 d5 2. c4 e6 3. Nc3 *");
    let not_adopted = open(&small, Color::White, &store);
    assert_eq!(learned_count(&not_adopted), 0);
    assert!(second_file.exists());
    assert!(third_file.exists());
}

#[test]
fn candidate_choice_prefers_content_then_overlap_and_keeps_first_on_tie() {
    let candidate =
        |name: &str, matches_content: bool, overlap: usize| super::read_progress::Candidate {
            path: PathBuf::from(name),
            progress: RepertoireProgress::default(),
            matches_content,
            overlap,
        };
    let chosen = super::read_progress::pick_candidate(vec![
        candidate("a", false, 9),
        candidate("b", true, 0),
        candidate("c", true, 5),
    ])
    .unwrap();
    assert_eq!(chosen.path, PathBuf::from("c"));
    let overlap = super::read_progress::pick_candidate(vec![
        candidate("a", false, 2),
        candidate("b", false, 2),
    ])
    .unwrap();
    assert_eq!(overlap.path, PathBuf::from("a"));
    assert!(super::read_progress::pick_candidate(Vec::new()).is_none());
}

#[test]
fn read_only_progress_is_refused_without_changing_or_leaving_temp_files() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let key = rep.cards()[0].key.clone();
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), PracticeTime::utc(T0));
    progress
        .record_review(&key, ReviewGrade::Good, PracticeTime::utc(T0))
        .unwrap();
    save_white(&store, &pgn_path, "1. e4 *", &progress).unwrap();
    let file = store.progress_path(&pgn_path, Color::White);
    let before = fs::read(&file).unwrap();
    let permissions = fs::metadata(&file).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&file, read_only).unwrap();
    progress
        .record_review(
            &key,
            ReviewGrade::Good,
            PracticeTime::utc(DomainTimestamp(T0.0 + 10)),
        )
        .unwrap();
    assert!(matches!(
        save_white(&store, &pgn_path, "1. e4 *", &progress),
        Err(PracticeError::ReadOnly(path)) if path == file
    ));
    assert_eq!(fs::read(&file).unwrap(), before);
    fs::set_permissions(&file, permissions).unwrap();
    save_white(&store, &pgn_path, "1. e4 *", &progress).unwrap();
    assert!(fs::read(&file).unwrap() != before);
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
}

#[test]
fn storage_failures_are_reported_typed() {
    let dir = tempdir().unwrap();
    let blocker = dir.path().join("blocked");
    fs::write(&blocker, "a file").unwrap();
    let store = FilePracticeStore::new(&blocker);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), PracticeTime::utc(T0));
    assert!(matches!(
        save_white(&store, &pgn_path, "1. e4 *", &progress),
        Err(PracticeError::Write { .. })
    ));
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let target = store.progress_path(&pgn_path, Color::White);
    fs::create_dir(&target).unwrap();
    assert!(matches!(
        load_white(&store, &pgn_path, "1. e4 *", &[rep.cards()[0].key.clone()]),
        Err(PracticeError::Read { .. })
    ));
    let missing_profile = dir.path().join("missing-profile");
    let empty = FilePracticeStore::new(&missing_profile);
    let loaded = load_white(&empty, &pgn_path, "1. e4 *", &[rep.cards()[0].key.clone()]).unwrap();
    assert!(loaded.progress.cards.is_empty());
    assert!(loaded.notice.is_none());
}

#[test]
fn loading_an_empty_existing_profile_returns_empty_progress() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let loaded = load_white(&store, &pgn_path, "1. e4 *", &[rep.cards()[0].key.clone()]).unwrap();
    assert!(loaded.progress.cards.is_empty());
    assert!(loaded.notice.is_none());
}

#[test]
fn adopting_from_an_unreadable_profile_folder_reports_read_error() {
    let dir = tempdir().unwrap();
    let blocker = dir.path().join("blocked");
    fs::write(&blocker, "file").unwrap();
    let store = FilePracticeStore::new(&blocker);
    let target = blocker.join("target.json");
    let result = super::read_progress::adopt_other_file(
        &store,
        &super::read_progress::CandidateQuery {
            target: &target,
            content: "content",
            color: Color::White,
            keys: &[],
        },
    );
    assert!(matches!(result, Err(PracticeError::Read { .. })));
}

#[test]
fn scanning_candidates_skips_bad_names_directories_and_unreadable_files() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let target = profile.join("practice-openings-target.json");
    fs::write(profile.join("practice-openings-dir.json"), "x").unwrap();
    fs::create_dir(profile.join("practice-openings-sub.json")).unwrap();
    fs::write(profile.join("practice-openings-bad.json"), "not json").unwrap();
    fs::write(profile.join("unrelated.txt"), "ignored").unwrap();
    fs::write(
        profile.join("practice-openings-other.json"),
        r#"{"version":1,"source":"","color":"white","content":"other","progress":{"cards":{},"daily":{"day":0,"count":0}}}"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let name = std::ffi::OsString::from_vec(vec![0xff, b'.', b'j', b's', b'o', b'n']);
        fs::write(profile.join(name), "ignored").unwrap();
        std::os::unix::fs::symlink("missing", &target).unwrap_or(());
    }
    let keys = Vec::new();
    let target = profile.join("practice-openings-other.json");
    let candidates = super::read_progress::scan_candidates(
        &store,
        &super::read_progress::CandidateQuery {
            target: &target,
            content: "wanted",
            color: Color::White,
            keys: &keys,
        },
    )
    .unwrap();
    assert!(candidates.is_empty());
}

#[test]
fn adopting_onto_a_directory_target_reports_backup_error() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), PracticeTime::utc(T0));
    let old = write_pgn(dir.path(), "old.pgn", "1. e4 *");
    save_white(&store, &old, "1. e4 *", &progress).unwrap();
    fs::remove_file(&old).unwrap();
    let target = profile.join("occupied-dir");
    fs::create_dir(&target).unwrap();
    let keys = [rep.cards()[0].key.clone()];
    let result = super::read_progress::adopt_other_file(
        &store,
        &super::read_progress::CandidateQuery {
            target: &target,
            content: "1. e4 *",
            color: Color::White,
            keys: &keys,
        },
    );
    assert!(matches!(result, Err(PracticeError::Backup { .. })));
}

#[test]
fn saving_over_a_directory_target_reports_a_write_error() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let target = store.progress_path(&pgn_path, Color::White);
    fs::create_dir(&target).unwrap();
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), PracticeTime::utc(T0));
    assert!(matches!(
        save_white(&store, &pgn_path, "1. e4 *", &progress),
        Err(PracticeError::Write { .. })
    ));
}

#[test]
fn progress_with_unknown_future_fields_is_still_read() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), PracticeTime::utc(T0));
    save_white(&store, &pgn_path, "1. e4 *", &progress).unwrap();
    let file = store.progress_path(&pgn_path, Color::White);
    let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    value["extra"] = Value::Bool(true);
    fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
    let opened = open(&pgn_path, Color::White, &store);
    assert!(opened.notice.is_none());
    assert_eq!(opened.progress.cards.len(), 1);
}

#[test]
fn a_poisoned_store_lock_is_recovered() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path());
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = store.lock();
        panic!("poison");
    }));
    assert!(poisoned.is_err());
    let _guard = store.lock();
}

#[test]
fn quarantine_of_a_missing_file_reports_a_backup_error() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.json");
    let result = super::move_aside::quarantine(&missing, super::move_aside::Reason::Unreadable);
    assert!(matches!(result, Err(PracticeError::Backup { .. })));
}

#[test]
fn missing_drive_does_not_move_progress() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let usb = dir.path().join("usb");
    fs::create_dir(&usb).unwrap();
    let a = write_pgn(&usb, "a.pgn", "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 *");
    let b = write_pgn(dir.path(), "b.pgn", "1. e4 e5 2. Nf3 Nc6 3. Bc4 *");
    let opened = save_reviewed(&store, &a);
    let before = learned_count(&opened);
    let a_file = store.progress_path(&a, Color::White);
    let a_bytes = fs::read(&a_file).unwrap();
    fs::rename(&usb, dir.path().join("gone")).unwrap();
    let other = open(&b, Color::White, &store);
    assert_eq!(learned_count(&other), before);
    assert!(a_file.exists());
    assert_eq!(fs::read(&a_file).unwrap(), a_bytes);
    fs::rename(dir.path().join("gone"), &usb).unwrap();
    assert_eq!(learned_count(&open(&a, Color::White, &store)), before);
}

#[test]
fn only_missing_source_paths_count_as_gone() {
    let dir = tempdir().unwrap();
    let file = write_pgn(dir.path(), "plain", "x");
    assert!(super::read_progress::old_source_is_gone(
        dir.path().join("missing").to_string_lossy().as_ref()
    ));
    let not_a_directory = file.join("child");
    assert!(!super::read_progress::old_source_is_gone(
        not_a_directory.to_string_lossy().as_ref()
    ));
    assert!(!super::read_progress::old_source_is_gone(""));
}

#[test]
fn only_progress_files_are_searched_for_a_moved_repertoire() {
    use super::encode_file::is_progress_file_name;
    assert!(is_progress_file_name("practice-openings-1f.json"));
    assert!(!is_progress_file_name(
        "practice-openings-1f.json.unreadable-1"
    ));
    assert!(!is_progress_file_name("choices.json"));
}

#[test]
fn a_file_with_the_progress_of_the_other_side_is_moved_aside() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let pgn = write_pgn(dir.path(), "rep.pgn", "1. e4 e5 2. Nf3 *");
    save_reviewed(&store, &pgn);
    let black = store.progress_path(&pgn, Color::Black);
    fs::copy(store.progress_path(&pgn, Color::White), &black).unwrap();
    let opened = open(&pgn, Color::Black, &store);
    assert_eq!(reviewed_cards(&opened), 0);
    assert!(matches!(
        opened.notice,
        Some(PracticeNotice::UnreadableFile { .. })
    ));
}

#[test]
fn progress_is_taken_over_only_for_the_same_side_and_from_a_file_that_is_gone() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let text = "1. e4 e5 2. Nf3 *";
    let old = write_pgn(dir.path(), "old.pgn", text);
    save_reviewed(&store, &old);
    let copy = write_pgn(dir.path(), "copy.pgn", text);
    let reviewed = |color| reviewed_cards(&open(&copy, color, &store));
    assert_eq!(reviewed(Color::White), 0, "the old file still exists");
    fs::remove_file(&old).unwrap();
    assert_eq!(reviewed(Color::Black), 0, "the other side");
    assert_eq!(reviewed(Color::White), 1);
}

#[test]
fn a_repertoire_without_cards_takes_over_nothing() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let old = write_pgn(dir.path(), "old.pgn", "1. e4 e5 2. Nf3 *");
    save_reviewed(&store, &old);
    fs::remove_file(&old).unwrap();
    let empty = write_pgn(dir.path(), "empty.pgn", "*");
    assert!(open(&empty, Color::White, &store).progress.cards.is_empty());
}
