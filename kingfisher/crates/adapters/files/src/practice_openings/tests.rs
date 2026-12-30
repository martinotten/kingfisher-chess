use std::fs;
use std::path::{Path, PathBuf};

use kingfisher_app::practice_openings::{
    Color, OpenedRepertoire, PracticeError, PracticeNotice, PracticeStore, Repertoire,
    RepertoireProgress, SessionOptions,
};
use kingfisher_domain::schedule_review::{ReviewGrade, Timestamp};
use serde_json::Value;
use tempfile::tempdir;

use super::FilePracticeStore;

const T0: Timestamp = Timestamp(1_000_000);

fn write_pgn(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

fn save_reviewed(store: &FilePracticeStore, pgn_path: &Path) -> OpenedRepertoire {
    let opened = OpenedRepertoire::open(pgn_path, Color::White, store, T0).unwrap();
    let mut session = opened.start_session(SessionOptions::default(), T0);
    let key = session.current().unwrap().key;
    let expected = opened.repertoire.card(&key).unwrap().expected[0].chess_move;
    session.answer(&expected, Timestamp(T0.0 + 10)).unwrap();
    opened.save_progress(store, session.progress()).unwrap();
    OpenedRepertoire::open(pgn_path, Color::White, store, T0).unwrap()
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
    let opened = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
    assert!(opened.notice.is_none());
    assert_eq!(opened.repertoire.cards().len(), 2);
    let mut session = opened.start_session(SessionOptions::default(), T0);
    let key = session.current().unwrap().key;
    let expected = opened.repertoire.card(&key).unwrap().expected[0].chess_move;
    session.answer(&expected, Timestamp(T0.0 + 1)).unwrap();
    opened.save_progress(&store, session.progress()).unwrap();
    let file = store.progress_path(&pgn_path);
    assert_eq!(
        fs::read_dir(&profile)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>(),
        vec![file.clone()]
    );
    let json: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["version"], Value::from(1_u64));
    assert!(json.get("content").and_then(Value::as_str).is_some());
    let reopened = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
    assert!(reopened.notice.is_none());
    let stored = reopened.progress.card(&key).unwrap();
    assert_eq!(stored.reviews, 1);
    assert!(
        reopened
            .repertoire
            .cards()
            .iter()
            .any(|card| card.key == key)
    );
}

#[test]
fn unreadable_progress_is_moved_aside_reported_and_numbered() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let target = store.progress_path(&pgn_path);
    let earlier = profile.join(format!(
        "{}.unreadable-1",
        target.file_name().unwrap().to_string_lossy()
    ));
    fs::write(&earlier, "earlier").unwrap();
    fs::write(&target, "not json").unwrap();
    let opened = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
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
    assert_eq!(
        opened
            .progress
            .card(&opened.repertoire.cards()[0].key)
            .unwrap()
            .reviews,
        0
    );
}

#[test]
fn every_malformed_progress_shape_is_kept_aside_and_reported() {
    let cases = [
        "[]",
        "{}",
        r#"{"version":"one"}"#,
        r#"{"version":0}"#,
        r#"{"version":1}"#,
        r#"{"version":1,"content":"x","progress":[]}"#,
    ];
    for content in cases {
        let dir = tempdir().unwrap();
        let profile = dir.path().join("profile");
        fs::create_dir_all(&profile).unwrap();
        let store = FilePracticeStore::new(&profile);
        let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
        let target = store.progress_path(&pgn_path);
        fs::write(&target, content).unwrap();
        let opened = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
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
fn newer_progress_file_is_moved_aside_and_reported() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let target = store.progress_path(&pgn_path);
    fs::write(&target, r#"{"version":99,"future":true}"#).unwrap();
    let opened = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
    let backup = profile.join(format!(
        "{}.newer-v99-1",
        target.file_name().unwrap().to_string_lossy()
    ));
    assert_eq!(
        opened.notice,
        Some(PracticeNotice::NewerVersion {
            path: target.clone(),
            version: 99,
            backup: backup.clone(),
        })
    );
    assert!(!target.exists());
    assert_eq!(
        fs::read_to_string(backup).unwrap(),
        r#"{"version":99,"future":true}"#
    );
}

#[test]
fn pgn_edits_keep_progress_of_unchanged_positions() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 e5 2. Nf3 *");
    let opened = save_reviewed(&store, &pgn_path);
    let root = opened.repertoire.cards()[0].key.clone();
    assert_eq!(opened.progress.card(&root).unwrap().reviews, 1);
    fs::write(&pgn_path, "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 3. Bb5 *").unwrap();
    let expanded = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
    assert!(expanded.notice.is_none());
    assert_eq!(expanded.progress.card(&root).unwrap().reviews, 1);
    assert!(expanded.repertoire.cards().len() > 3);
    fs::write(&pgn_path, "1. e4 *").unwrap();
    let removed = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
    assert_eq!(removed.repertoire.cards().len(), 1);
    assert_eq!(removed.progress.card(&root).unwrap().reviews, 1);
    assert_eq!(removed.progress.cards.len(), 1);
}

#[test]
fn renamed_pgn_follows_progress_by_content_and_by_overlap() {
    let dir = tempdir().unwrap();
    let store = FilePracticeStore::new(dir.path().join("profile"));
    let original = write_pgn(dir.path(), "a.pgn", "1. e4 e5 2. Nf3 *");
    let opened = save_reviewed(&store, &original);
    let root = opened.repertoire.cards()[0].key.clone();
    let first_file = store.progress_path(&original);
    let renamed = dir.path().join("b.pgn");
    fs::rename(&original, &renamed).unwrap();
    let moved = OpenedRepertoire::open(&renamed, Color::White, &store, T0).unwrap();
    assert_eq!(moved.progress.card(&root).unwrap().reviews, 1);
    let second_file = store.progress_path(&renamed);
    assert!(second_file.exists());
    assert!(!first_file.exists());

    fs::write(&renamed, "1. e4 e5 2. Nf3 Nc6 3. Bb5 *").unwrap();
    let edited = dir.path().join("c.pgn");
    fs::rename(&renamed, &edited).unwrap();
    fs::write(dir.path().join("unrelated.txt"), "not progress").unwrap();
    let adopted = OpenedRepertoire::open(&edited, Color::White, &store, T0).unwrap();
    assert_eq!(adopted.progress.card(&root).unwrap().reviews, 1);
    let third_file = store.progress_path(&edited);
    assert!(third_file.exists());
    assert!(!second_file.exists());
}

#[test]
fn candidate_choice_prefers_matching_content_then_more_overlapping_cards() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    let store = FilePracticeStore::new(&profile);
    let pgn = "1. e4 e5 2. Nf3 *";
    let one = write_pgn(dir.path(), "one.pgn", pgn);
    let two = write_pgn(dir.path(), "two.pgn", pgn);
    save_reviewed(&store, &one);
    save_reviewed(&store, &two);
    let content_copy = write_pgn(dir.path(), "copy.pgn", pgn);
    let opened = OpenedRepertoire::open(&content_copy, Color::White, &store, T0).unwrap();
    assert!(opened.progress.cards.values().any(|card| card.reviews == 1));
    assert!(store.progress_path(&content_copy).exists());
}

#[test]
fn read_only_progress_is_refused_without_changing_or_leaving_temp_files() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let mut progress = RepertoireProgress::new();
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let key = rep.cards()[0].key.clone();
    progress.sync(rep.cards(), T0);
    progress.record_review(&key, ReviewGrade::Good, T0).unwrap();
    store
        .save_progress(&pgn_path, "1. e4 *", &progress)
        .unwrap();
    let file = store.progress_path(&pgn_path);
    let before = fs::read(&file).unwrap();
    let permissions = fs::metadata(&file).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&file, read_only).unwrap();
    progress
        .record_review(&key, ReviewGrade::Good, Timestamp(T0.0 + 10))
        .unwrap();
    assert!(matches!(
        store.save_progress(&pgn_path, "1. e4 *", &progress),
        Err(PracticeError::ReadOnly(path)) if path == file
    ));
    assert_eq!(fs::read(&file).unwrap(), before);
    fs::set_permissions(&file, permissions).unwrap();
    store
        .save_progress(&pgn_path, "1. e4 *", &progress)
        .unwrap();
    assert!(fs::read(&file).unwrap() != before);
    assert_eq!(
        fs::read_dir(&profile).unwrap().count(),
        1,
        "no temporary files remain"
    );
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
    progress.sync(rep.cards(), T0);
    assert!(matches!(
        store.save_progress(&pgn_path, "1. e4 *", &progress),
        Err(PracticeError::Write { .. })
    ));

    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let target = store.progress_path(&pgn_path);
    fs::create_dir(&target).unwrap();
    assert!(matches!(
        store.load_progress(&pgn_path, "1. e4 *", &[rep.cards()[0].key.clone()]),
        Err(PracticeError::Read { .. })
    ));
    let missing_profile = dir.path().join("missing-profile");
    let empty = FilePracticeStore::new(&missing_profile);
    let loaded = empty
        .load_progress(&pgn_path, "1. e4 *", &[rep.cards()[0].key.clone()])
        .unwrap();
    assert!(loaded.progress.cards.is_empty());
    assert!(loaded.notice.is_none());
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
    progress.sync(rep.cards(), T0);
    store
        .save_progress(&pgn_path, "1. e4 *", &progress)
        .unwrap();
    let file = store.progress_path(&pgn_path);
    let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    value["extra"] = Value::Bool(true);
    fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
    let opened = OpenedRepertoire::open(&pgn_path, Color::White, &store, T0).unwrap();
    assert!(opened.notice.is_none());
    assert_eq!(opened.progress.cards.len(), 1);
}

#[test]
fn quarantine_of_a_missing_file_reports_a_backup_error() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.json");
    let result = super::move_aside::quarantine(&missing, super::move_aside::Reason::Unreadable);
    assert!(matches!(result, Err(PracticeError::Backup { .. })));
}

#[test]
fn saving_over_a_directory_target_reports_a_write_error() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let target = store.progress_path(&pgn_path);
    fs::create_dir(&target).unwrap();
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), T0);
    assert!(matches!(
        store.save_progress(&pgn_path, "1. e4 *", &progress),
        Err(PracticeError::Write { .. })
    ));
}

#[test]
fn loading_an_empty_existing_profile_returns_empty_progress() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let pgn_path = write_pgn(dir.path(), "rep.pgn", "1. e4 *");
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let loaded = store
        .load_progress(&pgn_path, "1. e4 *", &[rep.cards()[0].key.clone()])
        .unwrap();
    assert!(loaded.progress.cards.is_empty());
    assert!(loaded.notice.is_none());
}

#[test]
fn adopting_from_an_unreadable_profile_folder_reports_read_error() {
    let dir = tempdir().unwrap();
    let blocker = dir.path().join("blocked");
    fs::write(&blocker, "file").unwrap();
    let store = FilePracticeStore::new(&blocker);
    let result = super::read_progress::adopt_other_file(
        &store,
        &blocker.join("target.json"),
        "content",
        &[],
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
    fs::create_dir(&target).unwrap();
    fs::create_dir(profile.join("practice-openings-dir.json")).unwrap();
    fs::write(profile.join("practice-openings-bad.json"), "not json").unwrap();
    fs::write(profile.join("unrelated.txt"), "ignored").unwrap();
    fs::write(
        profile.join("practice-openings-other.json"),
        r#"{"version":1,"content":"other","progress":{"cards":{},"daily":{"day":0,"count":0}}}"#,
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
    let candidates = super::read_progress::scan_candidates(
        &store,
        &profile.join("practice-openings-target.json"),
        "wanted",
        &keys,
    )
    .unwrap();
    assert!(candidates.is_empty());
}

#[test]
fn candidate_choice_branches_prefer_content_then_overlap_and_keep_first_on_tie() {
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
    let single = super::read_progress::pick_candidate(vec![candidate("x", false, 1)]).unwrap();
    assert_eq!(single.path, PathBuf::from("x"));
    assert!(super::read_progress::pick_candidate(Vec::new()).is_none());
}

#[test]
fn adopting_onto_a_directory_target_reports_backup_error() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let store = FilePracticeStore::new(&profile);
    let rep = Repertoire::from_pgn("1. e4 *", Color::White);
    let mut progress = RepertoireProgress::new();
    progress.sync(rep.cards(), T0);
    let old = write_pgn(dir.path(), "old.pgn", "1. e4 *");
    store.save_progress(&old, "1. e4 *", &progress).unwrap();
    let target = profile.join("occupied-dir");
    fs::create_dir(&target).unwrap();
    let result = super::read_progress::adopt_other_file(
        &store,
        &target,
        "1. e4 *",
        &[rep.cards()[0].key.clone()],
    );
    assert!(matches!(result, Err(PracticeError::Backup { .. })));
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
