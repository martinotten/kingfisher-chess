use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use kingfisher_app::browse_files::{
    BrowseError, EntryPath, FileKind, FileShelf, MoveEntry, NewFile, NewFolder, RenameEntry,
};
use serde_json::Value;

use super::send_trash::{SystemTrash, TrashFailure, TrashSender};
use super::*;

static COUNT_CALLS: AtomicUsize = AtomicUsize::new(0);

fn shelf(root: &Path) -> DiskShelf {
    DiskShelf::new(root).unwrap()
}

fn new_file_request(name: &str, kind: FileKind, contents: Option<&str>) -> NewFile {
    NewFile {
        parent: EntryPath::root(),
        name: name.to_owned(),
        kind,
        contents: contents.map(str::to_owned),
    }
}

fn create(shelf: &DiskShelf, name: &str, kind: FileKind, contents: &str) -> EntryPath {
    shelf
        .create_file(&new_file_request(name, kind, Some(contents)))
        .unwrap()
}

fn entry(value: &str) -> EntryPath {
    EntryPath::from_path(PathBuf::from(value)).unwrap()
}

fn count_lines(text: &str) -> usize {
    text.lines().count()
}

fn count_marked(text: &str) -> usize {
    COUNT_CALLS.fetch_add(1, Ordering::SeqCst);
    text.lines().filter(|line| *line == "GAME").count()
}

fn sidecar(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}.info"))
}

fn write_info(root: &Path, name: &str, text: &str) {
    fs::write(sidecar(root, name), text).unwrap();
}

fn json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn make_dir(path: &Path) {
    fs::create_dir_all(path).unwrap();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TrashMode {
    Move,
    FailNothing,
    FailAfterFirst,
    FailAfterAll,
}

#[derive(Clone)]
struct TestTrash {
    mode: TrashMode,
    calls: Arc<Mutex<Vec<Vec<PathBuf>>>>,
}

impl TestTrash {
    fn new(mode: TrashMode) -> Self {
        Self {
            mode,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn calls(&self) -> Vec<Vec<PathBuf>> {
        self.calls.lock().unwrap().clone()
    }
}

fn remove_path(path: &Path) -> Result<(), TrashFailure> {
    let metadata = fs::symlink_metadata(path).map_err(|_| TrashFailure)?;
    if metadata.is_dir() {
        fs::remove_dir_all(path).map_err(|_| TrashFailure)
    } else {
        fs::remove_file(path).map_err(|_| TrashFailure)
    }
}

impl TrashSender for TestTrash {
    fn send(&self, paths: &[PathBuf]) -> Result<(), TrashFailure> {
        self.calls.lock().unwrap().push(paths.to_vec());
        match self.mode {
            TrashMode::Move => {
                for path in paths {
                    remove_path(path)?;
                }
                Ok(())
            }
            TrashMode::FailNothing => Err(TrashFailure),
            TrashMode::FailAfterFirst => {
                if let Some(first) = paths.first() {
                    assert!(remove_path(first).is_ok());
                }
                Err(TrashFailure)
            }
            TrashMode::FailAfterAll => {
                for path in paths {
                    remove_path(path)?;
                }
                Err(TrashFailure)
            }
        }
    }
}

fn trash_shelf(root: &Path, mode: TrashMode) -> (DiskShelf, TestTrash) {
    let trash = TestTrash::new(mode);
    let shelf = DiskShelf::with_trash(root, Box::new(trash.clone())).unwrap();
    (shelf, trash)
}

#[test]
fn constructor_creates_missing_root_and_rejects_files_and_links() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("documents");
    let opened = DiskShelf::new(&missing).unwrap();
    assert!(missing.is_dir());
    let listed = opened.list(count_lines).unwrap();
    assert!(listed.is_empty());

    let file = temp.path().join("file");
    fs::write(&file, "x").unwrap();
    assert!(matches!(
        DiskShelf::new(&file),
        Err(BrowseError::NotRegularFile)
    ));
    #[cfg(unix)]
    {
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&missing, &link).unwrap();
        assert!(matches!(
            DiskShelf::new(&link),
            Err(BrowseError::NotRegularFile)
        ));
    }
}

#[test]
fn list_skips_links_non_pgn_and_sidecars_and_sorts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "zeta", FileKind::Game, "GAME\nGAME");
    create(&shelf, "alpha", FileKind::Repertoire, "GAME");
    make_dir(&root.join("openings"));
    create(&shelf, "nested", FileKind::Puzzle, "GAME");
    fs::write(root.join("notes.txt"), "not a game").unwrap();
    fs::write(root.join("openings/readme.md"), "x").unwrap();
    fs::rename(root.join("nested.pgn"), root.join("openings/nested.PGN")).unwrap();
    fs::rename(root.join("nested.info"), root.join("openings/nested.info")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("alpha.pgn"), root.join("linked.pgn")).unwrap();
        std::os::unix::fs::symlink(root.join("openings"), root.join("linked-dir")).unwrap();
    }
    let entries = shelf.list(count_lines).unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["openings", "alpha", "zeta"]);
    assert_eq!(entries[0].kind, FileKind::Folder);
    assert_eq!(entries[1].kind, FileKind::Repertoire);
    assert_eq!(entries[2].game_count, 2);
    assert_eq!(entries[0].children[0].name, "nested");
    assert_eq!(entries[0].children[0].path, entry("openings/nested.PGN"));
}

#[test]
fn list_reads_sidecar_kind_and_tags_with_defaults() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for name in [
        "full",
        "no-tags",
        "bad-json",
        "wrong-type",
        "folder-type",
        "bad-tags",
        "tag-type",
    ] {
        fs::write(root.join(format!("{name}.pgn")), "GAME").unwrap();
    }
    write_info(
        root,
        "full",
        r#"{"type":"game","tags":["a","b"],"extra":{"x":1}}"#,
    );
    write_info(root, "no-tags", r#"{"type":"tournament"}"#);
    write_info(root, "bad-json", "not json");
    write_info(root, "wrong-type", r#"{"type":"unknown","tags":[]}"#);
    write_info(root, "folder-type", r#"{"type":"folder","tags":[]}"#);
    write_info(root, "bad-tags", r#"{"type":"game","tags":"x"}"#);
    write_info(root, "tag-type", r#"{"type":"game","tags":[1]}"#);
    let shelf = shelf(root);
    let entries = shelf.list(count_lines).unwrap();
    let find = |name: &str| {
        entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap()
            .clone()
    };
    assert_eq!(find("full").kind, FileKind::Game);
    assert_eq!(find("full").tags, ["a", "b"]);
    assert_eq!(find("no-tags").kind, FileKind::Tournament);
    assert!(find("no-tags").tags.is_empty());
    for name in [
        "bad-json",
        "wrong-type",
        "folder-type",
        "bad-tags",
        "tag-type",
    ] {
        assert_eq!(find(name).kind, FileKind::Other, "{name}");
        assert!(find(name).tags.is_empty(), "{name}");
    }
}

#[test]
fn list_cache_reuses_count_for_same_stamp_and_recomputes_on_change() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("game.pgn"), "GAME\nGAME").unwrap();
    let shelf = shelf(root);
    COUNT_CALLS.store(0, Ordering::SeqCst);
    let first = shelf.list(count_marked).unwrap();
    assert_eq!(first[0].game_count, 2);
    let second = shelf.list(count_marked).unwrap();
    assert_eq!(second[0].game_count, 2);
    assert_eq!(COUNT_CALLS.load(Ordering::SeqCst), 1);
    fs::write(root.join("game.pgn"), "GAME\nGAME\nGAME").unwrap();
    let third = shelf.list(count_marked).unwrap();
    assert_eq!(third[0].game_count, 3);
    assert_eq!(COUNT_CALLS.load(Ordering::SeqCst), 2);
}

#[test]
fn list_counts_unreadable_content_as_zero_and_ignores_bad_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("empty.pgn"), "").unwrap();
    assert_eq!(shelf.list(count_lines).unwrap()[0].game_count, 0);
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let weird = root.join(OsString::from_vec(vec![b'x', 0xff, b'.', b'p', b'g', b'n']));
        fs::write(weird, "GAME").unwrap();
        assert_eq!(shelf.list(count_lines).unwrap().len(), 1);
    }
}

#[test]
fn create_file_writes_trimmed_content_and_old_sidecar_format() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let path = shelf
        .create_file(&new_file_request(
            " study.pgn ",
            FileKind::Repertoire,
            Some("  1. e4 *  "),
        ))
        .unwrap();
    assert_eq!(path, entry("study.pgn"));
    assert_eq!(
        fs::read_to_string(root.join("study.pgn")).unwrap(),
        "1. e4 *"
    );
    assert_eq!(
        fs::read_to_string(root.join("study.info")).unwrap(),
        r#"{"type":"repertoire","tags":[]}"#
    );
}

#[test]
fn create_file_uses_default_pgn_for_missing_or_blank_content() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    shelf
        .create_file(&new_file_request("blank", FileKind::Game, None))
        .unwrap();
    shelf
        .create_file(&new_file_request("spaces", FileKind::Game, Some("  ")))
        .unwrap();
    for name in ["blank.pgn", "spaces.pgn"] {
        let content = fs::read_to_string(root.join(name)).unwrap();
        assert!(content.starts_with("[Event \"?\"]"));
        assert!(content.contains("[Result \"*\"]"));
    }
}

#[test]
fn create_file_refuses_collisions_without_touching_existing_data() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("taken.pgn"), "old").unwrap();
    assert_eq!(
        shelf.create_file(&new_file_request("taken", FileKind::Game, Some("new"))),
        Err(BrowseError::AlreadyExists)
    );
    assert_eq!(fs::read_to_string(root.join("taken.pgn")).unwrap(), "old");
    fs::write(root.join("stray.info"), "{}").unwrap();
    assert_eq!(
        shelf.create_file(&new_file_request("stray", FileKind::Game, Some("new"))),
        Err(BrowseError::AlreadyExists)
    );
    assert!(!root.join("stray.pgn").exists());
    fs::write(root.join("link-target"), "x").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("link-target"), root.join("symlink.pgn")).unwrap();
        assert_eq!(
            shelf.create_file(&new_file_request("symlink", FileKind::Game, Some("new"))),
            Err(BrowseError::AlreadyExists)
        );
    }
}

#[test]
fn create_file_rejects_invalid_requests_and_missing_parents() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    assert_eq!(
        shelf.create_file(&new_file_request("bad/name", FileKind::Game, None)),
        Err(BrowseError::InvalidName)
    );
    assert_eq!(
        shelf.create_file(&new_file_request("game", FileKind::Folder, None)),
        Err(BrowseError::InvalidKind)
    );
    let missing_parent = NewFile {
        parent: entry("missing"),
        name: "game".to_owned(),
        kind: FileKind::Game,
        contents: None,
    };
    assert_eq!(
        shelf.create_file(&missing_parent),
        Err(BrowseError::NotFound)
    );
    fs::write(root.join("plain"), "x").unwrap();
    let file_parent = NewFile {
        parent: entry("plain"),
        name: "game".to_owned(),
        kind: FileKind::Game,
        contents: None,
    };
    assert_eq!(
        shelf.create_file(&file_parent),
        Err(BrowseError::NotRegularFile)
    );
}

#[test]
fn create_file_rolls_back_pgn_when_sidecar_name_is_too_long() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let stem = "s".repeat(251);
    let result = shelf.create_file(&new_file_request(&stem, FileKind::Game, Some("1. e4 *")));
    assert_eq!(result, Err(BrowseError::Io));
    assert!(!root.join(format!("{stem}.pgn")).exists());
}

#[test]
fn create_folder_creates_one_level_without_overwriting() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let request = |name: &str| NewFolder {
        parent: EntryPath::root(),
        name: name.to_owned(),
    };
    let created = shelf.create_folder(&request("  open  ")).unwrap();
    assert_eq!(created, entry("open"));
    assert!(root.join("open").is_dir());
    assert_eq!(
        shelf.create_folder(&request("open")),
        Err(BrowseError::AlreadyExists)
    );
    fs::write(root.join("file"), "x").unwrap();
    assert_eq!(
        shelf.create_folder(&request("file")),
        Err(BrowseError::AlreadyExists)
    );
    assert_eq!(
        shelf.create_folder(&request("bad/name")),
        Err(BrowseError::InvalidName)
    );
    let nested = NewFolder {
        parent: entry("open"),
        name: "child".to_owned(),
    };
    assert_eq!(shelf.create_folder(&nested), Ok(entry("open/child")));
    let missing = NewFolder {
        parent: entry("missing"),
        name: "child".to_owned(),
    };
    assert_eq!(shelf.create_folder(&missing), Err(BrowseError::NotFound));
}

#[test]
fn duplicate_copies_pgn_and_sidecar_with_increasing_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Repertoire, "1. e4 *");
    write_info(
        root,
        "study",
        r#"{"type":"repertoire","tags":["x"],"custom":42}"#,
    );
    let first = shelf.duplicate(&entry("study.pgn")).unwrap();
    let second = shelf.duplicate(&entry("study.pgn")).unwrap();
    let third = shelf.duplicate(&entry("study.pgn")).unwrap();
    assert_eq!(first, entry("study copy.pgn"));
    assert_eq!(second, entry("study copy 2.pgn"));
    assert_eq!(third, entry("study copy 3.pgn"));
    assert_eq!(
        fs::read(root.join("study copy.pgn")).unwrap(),
        fs::read(root.join("study.pgn")).unwrap()
    );
    assert_eq!(
        fs::read(root.join("study copy.info")).unwrap(),
        fs::read(root.join("study.info")).unwrap()
    );
}

#[test]
fn duplicate_skips_colliding_names_and_handles_missing_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("plain.pgn"), "1. d4 *").unwrap();
    fs::write(root.join("plain copy.pgn"), "keep").unwrap();
    fs::write(root.join("plain copy 2.info"), "keep").unwrap();
    let copy = shelf.duplicate(&entry("plain.pgn")).unwrap();
    assert_eq!(copy, entry("plain copy 3.pgn"));
    assert_eq!(
        fs::read_to_string(root.join("plain copy.pgn")).unwrap(),
        "keep"
    );
    assert!(!root.join("plain copy 3.info").exists());
}

#[test]
fn duplicate_rejects_folders_root_and_missing_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    make_dir(&root.join("folder"));
    assert_eq!(
        shelf.duplicate(&entry("folder")),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(
        shelf.duplicate(&EntryPath::root()),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.duplicate(&entry("missing.pgn")),
        Err(BrowseError::NotFound)
    );
}

#[test]
fn duplicate_rolls_back_copy_when_sidecar_name_is_too_long() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let stem = "s".repeat(246);
    fs::write(root.join(format!("{stem}.pgn")), "1. e4 *").unwrap();
    write_info(root, &stem, r#"{"type":"game","tags":[]}"#);
    let result = shelf.duplicate(&entry(&format!("{stem}.pgn")));
    assert_eq!(result, Err(BrowseError::Io));
    assert!(!root.join(format!("{stem} copy.pgn")).exists());
}

#[test]
fn rename_file_moves_sidecar_and_preserves_unknown_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Repertoire, "1. e4 *");
    let original_info = r#"{"type":"repertoire","tags":["open"],"extra":7}"#;
    write_info(root, "study", original_info);
    let renamed = shelf
        .rename(&RenameEntry {
            path: entry("study.pgn"),
            new_name: "renamed.pgn".to_owned(),
        })
        .unwrap();
    assert_eq!(renamed, entry("renamed.pgn"));
    assert!(!root.join("study.pgn").exists());
    assert!(!root.join("study.info").exists());
    assert_eq!(
        fs::read_to_string(root.join("renamed.pgn")).unwrap(),
        "1. e4 *"
    );
    assert_eq!(
        fs::read_to_string(root.join("renamed.info")).unwrap(),
        original_info
    );
}

#[test]
fn rename_file_same_name_is_noop_and_missing_sidecar_is_allowed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("plain.pgn"), "1. d4 *").unwrap();
    let same = shelf
        .rename(&RenameEntry {
            path: entry("plain.pgn"),
            new_name: "plain".to_owned(),
        })
        .unwrap();
    assert_eq!(same, entry("plain.pgn"));
    assert_eq!(
        fs::read_to_string(root.join("plain.pgn")).unwrap(),
        "1. d4 *"
    );
    let renamed = shelf
        .rename(&RenameEntry {
            path: entry("plain.pgn"),
            new_name: "next".to_owned(),
        })
        .unwrap();
    assert_eq!(renamed, entry("next.pgn"));
    assert!(!root.join("next.info").exists());
}

#[test]
fn rename_file_refuses_pgn_and_sidecar_collisions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "first", FileKind::Game, "1. e4 *");
    create(&shelf, "second", FileKind::Puzzle, "1. d4 *");
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: entry("first.pgn"),
            new_name: "second".to_owned(),
        }),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("first.pgn").is_file());
    assert!(root.join("first.info").is_file());
    fs::write(root.join("other.info"), "{}").unwrap();
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: entry("first.pgn"),
            new_name: "other".to_owned(),
        }),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("first.pgn").is_file());
    assert!(!root.join("other.pgn").exists());
}

#[test]
fn rename_folder_and_reject_root_and_bad_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    make_dir(&root.join("folder"));
    fs::write(root.join("folder/child.pgn"), "1. e4 *").unwrap();
    let renamed = shelf
        .rename(&RenameEntry {
            path: entry("folder"),
            new_name: "renamed".to_owned(),
        })
        .unwrap();
    assert_eq!(renamed, entry("renamed"));
    assert!(root.join("renamed/child.pgn").is_file());
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: entry("renamed"),
            new_name: "renamed".to_owned(),
        }),
        Ok(entry("renamed"))
    );
    make_dir(&root.join("other"));
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: entry("renamed"),
            new_name: "other".to_owned(),
        }),
        Err(BrowseError::AlreadyExists)
    );
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: EntryPath::root(),
            new_name: "x".to_owned(),
        }),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: entry("renamed"),
            new_name: "bad/name".to_owned(),
        }),
        Err(BrowseError::InvalidName)
    );
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: entry("missing.pgn"),
            new_name: "x".to_owned(),
        }),
        Err(BrowseError::NotFound)
    );
}

#[test]
fn rename_rolls_back_pgn_when_sidecar_target_is_too_long() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Repertoire, "1. e4 *");
    let long = "t".repeat(251);
    let error = shelf
        .rename(&RenameEntry {
            path: entry("study.pgn"),
            new_name: long.clone(),
        })
        .unwrap_err();
    assert!(matches!(error, BrowseError::Io));
    assert!(root.join("study.pgn").is_file());
    assert!(root.join("study.info").is_file());
    assert!(!root.join(format!("{long}.pgn")).exists());
}

#[test]
fn rename_rejects_symlink_source_and_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    #[cfg(unix)]
    {
        fs::write(root.join("target.pgn"), "1. e4 *").unwrap();
        std::os::unix::fs::symlink(root.join("target.pgn"), root.join("link.pgn")).unwrap();
        assert_eq!(
            shelf.rename(&RenameEntry {
                path: entry("link.pgn"),
                new_name: "new".to_owned(),
            }),
            Err(BrowseError::NotRegularFile)
        );
        let source = create(&shelf, "source", FileKind::Game, "1. e4 *");
        fs::remove_file(root.join("source.info")).unwrap();
        fs::write(root.join("real.info"), "{}").unwrap();
        std::os::unix::fs::symlink(root.join("real.info"), root.join("source.info")).unwrap();
        assert_eq!(
            shelf.rename(&RenameEntry {
                path: source,
                new_name: "new".to_owned(),
            }),
            Err(BrowseError::NotRegularFile)
        );
    }
    #[cfg(not(unix))]
    {
        let _ = (root, shelf);
    }
}

#[test]
fn move_file_moves_sidecar_and_returns_new_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Puzzle, "1. c4 *");
    write_info(root, "study", r#"{"type":"puzzle","tags":["t"],"x":1}"#);
    let target = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "archive".to_owned(),
        })
        .unwrap();
    let moved = shelf
        .move_entry(&MoveEntry {
            path: entry("study.pgn"),
            target_folder: target,
        })
        .unwrap();
    assert_eq!(moved, entry("archive/study.pgn"));
    assert!(root.join("archive/study.pgn").is_file());
    assert_eq!(
        fs::read_to_string(root.join("archive/study.info")).unwrap(),
        r#"{"type":"puzzle","tags":["t"],"x":1}"#
    );
    assert!(!root.join("study.pgn").exists());
    assert!(!root.join("study.info").exists());
}

#[test]
fn move_into_same_folder_is_noop_and_missing_sidecar_moves_only_pgn() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("plain.pgn"), "1. d4 *").unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("plain.pgn"),
            target_folder: EntryPath::root(),
        }),
        Ok(entry("plain.pgn"))
    );
    let target = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "archive".to_owned(),
        })
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("plain.pgn"),
            target_folder: target,
        }),
        Ok(entry("archive/plain.pgn"))
    );
    assert!(!root.join("archive/plain.info").exists());
}

#[test]
fn move_folder_rejects_moving_into_itself_or_a_child() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    make_dir(&root.join("a/b"));
    let a = entry("a");
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: a.clone(),
            target_folder: entry("a/b"),
        }),
        Err(BrowseError::InvalidMove)
    );
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: a.clone(),
            target_folder: a,
        }),
        Err(BrowseError::InvalidMove)
    );
    assert!(root.join("a/b").is_dir());
}

#[test]
fn move_folder_moves_subtree_and_refuses_collisions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    make_dir(&root.join("a/b"));
    let c = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "c".to_owned(),
        })
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("a"),
            target_folder: c.clone(),
        }),
        Ok(entry("c/a"))
    );
    assert!(root.join("c/a/b").is_dir());
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("c/a/b"),
            target_folder: c,
        }),
        Ok(entry("c/b"))
    );
    let d = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "d".to_owned(),
        })
        .unwrap();
    make_dir(&root.join("d/b"));
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("c/b"),
            target_folder: d,
        }),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("c/b").is_dir());
}

#[cfg(unix)]
#[test]
fn move_rejects_target_folder_that_is_a_symbolic_link() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "file", FileKind::Game, "1. e4 *");
    let folder = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "real".to_owned(),
        })
        .unwrap();
    assert_eq!(folder, entry("real"));
    std::os::unix::fs::symlink(root.join("real"), root.join("linked")).unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("file.pgn"),
            target_folder: entry("linked"),
        }),
        Err(BrowseError::NotRegularFile)
    );
    assert!(root.join("file.pgn").is_file());
}

#[test]
fn move_rejects_root_missing_target_and_file_source_conflicts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "one", FileKind::Game, "1. e4 *");
    create(&shelf, "two", FileKind::Game, "1. d4 *");
    let folder = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "folder".to_owned(),
        })
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: EntryPath::root(),
            target_folder: folder.clone(),
        }),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("one.pgn"),
            target_folder: entry("missing"),
        }),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("one.pgn"),
            target_folder: entry("two.pgn"),
        }),
        Err(BrowseError::NotRegularFile)
    );
    shelf
        .create_file(&NewFile {
            parent: folder.clone(),
            name: "one".to_owned(),
            kind: FileKind::Game,
            contents: Some("1. c4 *".to_owned()),
        })
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("one.pgn"),
            target_folder: folder,
        }),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("one.pgn").is_file());
}

#[test]
fn delete_moves_file_and_sidecar_to_system_trash_seam() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, trash) = trash_shelf(root, TrashMode::Move);
    create(&shelf, "game", FileKind::Game, "1. e4 *");
    shelf.delete(&entry("game.pgn")).unwrap();
    assert!(!root.join("game.pgn").exists());
    assert!(!root.join("game.info").exists());
    let calls = trash.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].len(), 2);
    assert_eq!(calls[0][0], root.join("game.pgn"));
    assert_eq!(calls[0][1], root.join("game.info"));
}

#[test]
fn delete_moves_file_without_sidecar_and_folder_recursively() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, trash) = trash_shelf(root, TrashMode::Move);
    fs::write(root.join("plain.pgn"), "1. d4 *").unwrap();
    shelf.delete(&entry("plain.pgn")).unwrap();
    assert_eq!(trash.calls()[0], vec![root.join("plain.pgn")]);
    make_dir(&root.join("folder/child"));
    fs::write(root.join("folder/child/game.pgn"), "1. e4 *").unwrap();
    shelf.delete(&entry("folder")).unwrap();
    assert!(!root.join("folder").exists());
    assert_eq!(trash.calls()[1], vec![root.join("folder")]);
}

#[test]
fn delete_reports_trash_failure_when_nothing_moved() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, _) = trash_shelf(root, TrashMode::FailNothing);
    create(&shelf, "game", FileKind::Game, "1. e4 *");
    assert_eq!(
        shelf.delete(&entry("game.pgn")),
        Err(BrowseError::TrashFailed)
    );
    assert!(root.join("game.pgn").is_file());
    assert!(root.join("game.info").is_file());
}

#[test]
fn delete_describes_partial_trash_with_remaining_paths() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, _) = trash_shelf(root, TrashMode::FailAfterFirst);
    create(&shelf, "game", FileKind::Game, "1. e4 *");
    assert_eq!(
        shelf.delete(&entry("game.pgn")),
        Err(BrowseError::Partial {
            kept: vec![entry("game.info")]
        })
    );
    assert!(!root.join("game.pgn").exists());
    assert!(root.join("game.info").is_file());
}

#[test]
fn delete_succeeds_when_all_paths_moved_despite_trash_error() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, _) = trash_shelf(root, TrashMode::FailAfterAll);
    create(&shelf, "game", FileKind::Game, "1. e4 *");
    shelf.delete(&entry("game.pgn")).unwrap();
    assert!(!root.join("game.pgn").exists());
    assert!(!root.join("game.info").exists());
}

#[test]
fn delete_rejects_root_links_and_non_regular_sidecars() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, _) = trash_shelf(root, TrashMode::Move);
    assert_eq!(shelf.delete(&EntryPath::root()), Err(BrowseError::NotFound));
    assert_eq!(
        shelf.delete(&entry("missing.pgn")),
        Err(BrowseError::NotFound)
    );
    create(&shelf, "dir-sidecar", FileKind::Game, "1. e4 *");
    fs::remove_file(root.join("dir-sidecar.info")).unwrap();
    make_dir(&root.join("dir-sidecar.info"));
    assert_eq!(
        shelf.delete(&entry("dir-sidecar.pgn")),
        Err(BrowseError::NotRegularFile)
    );
    assert!(root.join("dir-sidecar.pgn").is_file());
    #[cfg(unix)]
    {
        fs::write(root.join("target.pgn"), "1. e4 *").unwrap();
        std::os::unix::fs::symlink(root.join("target.pgn"), root.join("link.pgn")).unwrap();
        assert_eq!(
            shelf.delete(&entry("link.pgn")),
            Err(BrowseError::NotRegularFile)
        );
        assert!(root.join("target.pgn").is_file());
    }
}

#[test]
fn system_trash_reports_failure_for_an_unreachable_path() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing-parent").join("file.pgn");
    assert!(SystemTrash.send(&[missing]).is_err());
}

#[test]
fn set_kind_keeps_tags_and_unknown_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Game, "1. e4 *");
    write_info(
        root,
        "study",
        r#"{"type":"game","tags":["open","white"],"custom":true,"nested":{"a":1},"list":[1,2]}"#,
    );
    shelf
        .set_kind(&entry("study.pgn"), FileKind::Puzzle)
        .unwrap();
    assert_eq!(
        fs::read_to_string(sidecar(root, "study")).unwrap(),
        r#"{"type":"puzzle","tags":["open","white"],"custom":true,"nested":{"a":1},"list":[1,2]}"#
    );
}

#[test]
fn set_kind_creates_missing_sidecar_and_adds_missing_tags() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("plain.pgn"), "1. d4 *").unwrap();
    shelf
        .set_kind(&entry("plain.pgn"), FileKind::Tournament)
        .unwrap();
    assert_eq!(
        fs::read_to_string(sidecar(root, "plain")).unwrap(),
        r#"{"type":"tournament","tags":[]}"#
    );
    write_info(root, "plain", r#"{"type":"game","extra":"kept"}"#);
    shelf
        .set_kind(&entry("plain.pgn"), FileKind::Other)
        .unwrap();
    let value = json(&sidecar(root, "plain"));
    assert_eq!(value["type"], "other");
    assert_eq!(value["extra"], "kept");
    assert_eq!(value["tags"], serde_json::json!([]));
}

#[test]
fn set_kind_rejects_invalid_sidecars_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("game.pgn"), "1. e4 *").unwrap();
    write_info(root, "game", "not json");
    assert_eq!(
        shelf.set_kind(&entry("game.pgn"), FileKind::Game),
        Err(BrowseError::InvalidInfo)
    );
    assert_eq!(
        fs::read_to_string(sidecar(root, "game")).unwrap(),
        "not json"
    );
    write_info(root, "game", "[1,2]");
    assert_eq!(
        shelf.set_kind(&entry("game.pgn"), FileKind::Game),
        Err(BrowseError::InvalidInfo)
    );
    assert_eq!(fs::read_to_string(sidecar(root, "game")).unwrap(), "[1,2]");
}

#[test]
fn set_kind_rejects_bad_targets_and_kinds() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "game", FileKind::Game, "1. e4 *");
    make_dir(&root.join("folder"));
    assert_eq!(
        shelf.set_kind(&entry("folder"), FileKind::Game),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(
        shelf.set_kind(&entry("game.pgn"), FileKind::Folder),
        Err(BrowseError::InvalidKind)
    );
    assert_eq!(
        shelf.set_kind(&EntryPath::root(), FileKind::Game),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.set_kind(&entry("missing.pgn"), FileKind::Game),
        Err(BrowseError::NotFound)
    );
    fs::remove_file(sidecar(root, "game")).unwrap();
    make_dir(&sidecar(root, "game"));
    assert_eq!(
        shelf.set_kind(&entry("game.pgn"), FileKind::Game),
        Err(BrowseError::NotRegularFile)
    );
}

#[cfg(unix)]
#[test]
fn set_kind_reports_read_only_sidecar_without_changes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "game", FileKind::Game, "1. e4 *");
    let info = sidecar(root, "game");
    let original = fs::metadata(&info).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&info, readonly).unwrap();
    let result = shelf.set_kind(&entry("game.pgn"), FileKind::Puzzle);
    fs::set_permissions(&info, original).unwrap();
    assert_eq!(result, Err(BrowseError::ReadOnly));
    assert_eq!(
        fs::read_to_string(&info).unwrap(),
        r#"{"type":"game","tags":[]}"#
    );
}

#[test]
fn list_recreates_deleted_root_and_rejects_replaced_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "game", FileKind::Game, "1. e4 *");
    fs::remove_dir_all(root).unwrap();
    assert!(shelf.list(count_lines).unwrap().is_empty());
    assert!(root.is_dir());
    fs::remove_dir_all(root).unwrap();
    fs::write(root, "x").unwrap();
    assert_eq!(shelf.list(count_lines), Err(BrowseError::NotRegularFile));
}

#[test]
fn root_under_a_file_fails_construction() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("file");
    fs::write(&file, "x").unwrap();
    assert!(matches!(
        DiskShelf::new(file.join("child")),
        Err(BrowseError::Io)
    ));
}

#[test]
fn list_defaults_sidecar_directory_and_missing_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for name in ["dir-sidecar", "missing-type", "null-tags"] {
        fs::write(root.join(format!("{name}.pgn")), "GAME").unwrap();
    }
    make_dir(&root.join("dir-sidecar.info"));
    write_info(root, "missing-type", r#"{"tags":["x"]}"#);
    write_info(root, "null-tags", r#"{"type":"game","tags":null}"#);
    let shelf = shelf(root);
    let entries = shelf.list(count_lines).unwrap();
    for name in ["dir-sidecar", "missing-type", "null-tags"] {
        let found = entries.iter().find(|entry| entry.name == name).unwrap();
        assert_eq!(found.kind, FileKind::Other, "{name}");
        assert!(found.tags.is_empty(), "{name}");
    }
}

#[test]
fn error_mapping_covers_each_kind() {
    use std::io;

    use super::resolve_entry::{map_io_error, map_metadata_error, map_write_error};
    use crate::write_atomically::WriteError;

    assert_eq!(
        map_io_error(io::Error::from(io::ErrorKind::AlreadyExists)),
        BrowseError::AlreadyExists
    );
    assert_eq!(
        map_io_error(io::Error::from(io::ErrorKind::NotFound)),
        BrowseError::NotFound
    );
    assert_eq!(
        map_io_error(io::Error::from(io::ErrorKind::PermissionDenied)),
        BrowseError::Io
    );
    assert_eq!(
        map_metadata_error(io::Error::from(io::ErrorKind::NotFound)),
        BrowseError::NotFound
    );
    assert_eq!(
        map_metadata_error(io::Error::from(io::ErrorKind::PermissionDenied)),
        BrowseError::Io
    );
    for error in [WriteError::AlreadyExists, WriteError::ChangedElsewhere] {
        assert_eq!(map_write_error(error), BrowseError::AlreadyExists);
    }
    assert_eq!(map_write_error(WriteError::ReadOnly), BrowseError::ReadOnly);
    assert_eq!(
        map_write_error(WriteError::Io(io::Error::from(io::ErrorKind::Other))),
        BrowseError::Io
    );
}

#[test]
fn duplicate_returns_collision_when_all_copy_names_are_taken() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("game.pgn"), "1. e4 *").unwrap();
    for attempt in 1..1000 {
        let name = if attempt == 1 {
            "game copy".to_owned()
        } else {
            format!("game copy {attempt}")
        };
        fs::write(root.join(format!("{name}.pgn")), "x").unwrap();
    }
    assert_eq!(
        shelf.duplicate(&entry("game.pgn")),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("game.pgn").is_file());
}

#[test]
fn write_new_reports_existing_targets_and_missing_parents() {
    use super::create_entries::write_new;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let existing = root.join("file.pgn");
    fs::write(&existing, "old").unwrap();
    assert!(!write_new(&existing, b"new").unwrap());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "old");
    assert_eq!(
        write_new(&root.join("missing").join("file.pgn"), b"x"),
        Err(BrowseError::Io)
    );
}

#[test]
fn write_copy_info_retries_after_existing_sidecar_and_keeps_pgn_clean() {
    use super::create_entries::{CopyOutcome, write_copy_info};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let pgn = root.join("copy.pgn");
    fs::write(&pgn, "pgn").unwrap();
    let info = root.join("copy.info");
    fs::write(&info, "taken").unwrap();
    let outcome = write_copy_info(&pgn, &info, b"new", &entry("copy.pgn")).unwrap();
    assert_eq!(outcome, CopyOutcome::Retry);
    assert!(!pgn.exists());
    assert_eq!(fs::read_to_string(&info).unwrap(), "taken");
}

#[test]
fn write_copy_info_cleans_pgn_when_sidecar_fails_and_succeeds_normally() {
    use super::create_entries::write_copy_info;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let pgn = root.join("copy.pgn");
    fs::write(&pgn, "pgn").unwrap();
    let bad_info = root.join("missing").join("copy.info");
    assert_eq!(
        write_copy_info(&pgn, &bad_info, b"new", &entry("copy.pgn")),
        Err(BrowseError::Io)
    );
    assert!(!pgn.exists());
    fs::write(&pgn, "pgn").unwrap();
    let info = root.join("fresh.info");
    let outcome = write_copy_info(&pgn, &info, b"new", &entry("copy.pgn")).unwrap();
    assert_eq!(outcome, super::create_entries::CopyOutcome::Done);
    assert!(pgn.is_file());
    assert_eq!(fs::read_to_string(&info).unwrap(), "new");
}

#[test]
fn remove_created_handles_present_missing_and_directory_paths() {
    use super::create_entries::remove_created;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("file.pgn");
    fs::write(&file, "x").unwrap();
    assert_eq!(remove_created(&file, &entry("file.pgn")), Ok(()));
    assert!(!file.exists());
    assert_eq!(remove_created(&file, &entry("file.pgn")), Ok(()));
    let directory = root.join("folder");
    make_dir(&directory);
    assert_eq!(
        remove_created(&directory, &entry("folder")),
        Err(BrowseError::Partial {
            kept: vec![entry("folder")]
        })
    );
    assert!(directory.is_dir());
}

#[test]
fn rollback_created_removes_new_pgn_or_reports_partial() {
    use super::create_entries::rollback_created;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("file.pgn");
    fs::write(&file, "x").unwrap();
    let result = rollback_created(&file, entry("file.pgn"), BrowseError::Io);
    assert_eq!(result, BrowseError::Io);
    assert!(!file.exists());
    let directory = root.join("folder.pgn");
    make_dir(&directory);
    let result = rollback_created(&directory, entry("folder.pgn"), BrowseError::AlreadyExists);
    assert_eq!(
        result,
        BrowseError::Partial {
            kept: vec![entry("folder.pgn")]
        }
    );
    assert!(directory.is_dir());
}

#[test]
fn list_count_missing_file_returns_zero() {
    use super::list_entries::count_games_at;

    let temp = tempfile::tempdir().unwrap();
    let shelf = shelf(temp.path());
    assert_eq!(
        count_games_at(&shelf, &temp.path().join("missing.pgn"), count_lines),
        0
    );
}

#[test]
fn path_helpers_report_metadata_and_rename_errors() {
    use super::resolve_entry::{rename_no_clobber, sidecar_present};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let missing = root.join("missing");
    let existing = root.join("existing");
    fs::write(&existing, "x").unwrap();
    assert_eq!(
        rename_no_clobber(&missing, &existing),
        Err(BrowseError::AlreadyExists)
    );
    assert_eq!(
        rename_no_clobber(&missing, &root.join("new")),
        Err(BrowseError::NotFound)
    );
    let too_long = root.join("x".repeat(300));
    assert_eq!(sidecar_present(&too_long), Err(BrowseError::Io));
    assert!(matches!(DiskShelf::new(too_long), Err(BrowseError::Io)));
}

#[test]
fn cache_recovers_from_poisoned_lock() {
    use super::resolve_entry::{cached_count, clear_cache, store_count};
    use crate::write_atomically::FileStamp;

    let temp = tempfile::tempdir().unwrap();
    let shelf = shelf(temp.path());
    let counts = &shelf.counts;
    let result = std::thread::scope(|scope| {
        let handle = scope.spawn(move || {
            let _guard = counts.lock().unwrap();
            panic!("poison the cache");
        });
        handle.join()
    });
    assert!(result.is_err());
    let stamp = FileStamp {
        len: 0,
        modified: None,
        sha256: [0; 32],
    };
    let path = temp.path().join("game.pgn");
    clear_cache(&shelf, &path);
    store_count(&shelf, &path, stamp.clone(), 3);
    assert_eq!(cached_count(&shelf, &path, &stamp), Some(3));
}

#[test]
fn rollback_relocation_reports_partial_when_source_is_occupied() {
    use super::move_entries::{FileLocations, rollback_relocation};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    make_dir(&root.join("dir"));
    let source_abs = root.join("a.pgn");
    let dest_abs = root.join("dir/output.pgn");
    fs::write(&source_abs, "source").unwrap();
    fs::write(&dest_abs, "dest").unwrap();
    let source = FileLocations::new(&entry("a.pgn"), source_abs).unwrap();
    let dest = FileLocations::new(&entry("dir/output.pgn"), dest_abs).unwrap();
    let result = rollback_relocation(&source, &dest, BrowseError::Io);
    assert_eq!(
        result,
        BrowseError::Partial {
            kept: vec![entry("dir/output.pgn"), entry("a.info")]
        }
    );
}

#[cfg(unix)]
#[test]
fn special_unix_files_are_rejected_by_mutations() {
    use std::os::unix::net::UnixListener;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let socket = UnixListener::bind(root.join("socket")).unwrap();
    assert_eq!(
        shelf.rename(&RenameEntry {
            path: entry("socket"),
            new_name: "renamed".to_owned(),
        }),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(
        shelf.set_kind(&entry("socket"), FileKind::Game),
        Err(BrowseError::NotRegularFile)
    );
    let folder = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "folder".to_owned(),
        })
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("socket"),
            target_folder: folder,
        }),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(
        shelf.delete(&entry("socket")),
        Err(BrowseError::NotRegularFile)
    );
    drop(socket);
}

#[test]
fn duplicate_skips_symlink_targets_without_following_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("plain.pgn"), "1. d4 *").unwrap();
    fs::write(root.join("target"), "keep").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("target"), root.join("plain copy.pgn")).unwrap();
        std::os::unix::fs::symlink(root.join("target"), root.join("plain copy 2.info")).unwrap();
        let copy = shelf.duplicate(&entry("plain.pgn")).unwrap();
        assert_eq!(copy, entry("plain copy 3.pgn"));
        assert_eq!(fs::read_to_string(root.join("target")).unwrap(), "keep");
    }
    #[cfg(not(unix))]
    {
        let copy = shelf.duplicate(&entry("plain.pgn")).unwrap();
        assert_eq!(copy, entry("plain copy.pgn"));
    }
}

#[test]
fn ensure_root_reports_unreadable_metadata() {
    use super::resolve_entry::ensure_root;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut broken = shelf(root);
    broken.root = root.join("x".repeat(300));
    assert_eq!(ensure_root(&broken), Err(BrowseError::Io));
}

#[test]
fn duplicate_retries_when_matching_source_has_colliding_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Game, "1. e4 *");
    fs::write(sidecar(root, "study copy"), "stray").unwrap();
    let copy = shelf.duplicate(&entry("study.pgn")).unwrap();
    assert_eq!(copy, entry("study copy 2.pgn"));
    assert!(!root.join("study copy.pgn").exists());
    assert_eq!(
        fs::read_to_string(sidecar(root, "study copy")).unwrap(),
        "stray"
    );
    assert!(sidecar(root, "study copy 2").is_file());
}

#[test]
fn list_ignores_symbolic_link_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("game.pgn"), "GAME").unwrap();
    fs::write(root.join("target"), r#"{"type":"game","tags":["target"]}"#).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("target"), sidecar(root, "game")).unwrap();
        let shelf = shelf(root);
        let entries = shelf.list(count_lines).unwrap();
        assert_eq!(entries[0].kind, FileKind::Other);
        assert!(entries[0].tags.is_empty());
    }
    #[cfg(not(unix))]
    {
        fs::write(
            sidecar(root, "game"),
            r#"{"type":"game","tags":["target"]}"#,
        )
        .unwrap();
        let shelf = shelf(root);
        assert_eq!(shelf.list(count_lines).unwrap()[0].kind, FileKind::Game);
    }
}

#[test]
fn create_and_duplicate_skip_dangling_symbolic_link_targets() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    #[cfg(unix)]
    {
        let outside = temp.path().join("outside");
        std::os::unix::fs::symlink(&outside, root.join("dangling.pgn")).unwrap();
        assert_eq!(
            shelf.create_file(&new_file_request(
                "dangling",
                FileKind::Game,
                Some("1. e4 *")
            )),
            Err(BrowseError::AlreadyExists)
        );
        assert!(!outside.exists());
        fs::remove_file(root.join("dangling.pgn")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("dangling.info")).unwrap();
        assert_eq!(
            shelf.create_file(&new_file_request(
                "dangling",
                FileKind::Game,
                Some("1. e4 *")
            )),
            Err(BrowseError::AlreadyExists)
        );
        assert!(!root.join("dangling.pgn").exists());
        assert!(!outside.exists());
        fs::remove_file(root.join("dangling.info")).unwrap();
        fs::write(root.join("source.pgn"), "1. d4 *").unwrap();
        fs::write(root.join("source.info"), r#"{"type":"game","tags":[]}"#).unwrap();
        let pgn_out = temp.path().join("outside-pgn");
        let info_out = temp.path().join("outside-info");
        std::os::unix::fs::symlink(&pgn_out, root.join("source copy.pgn")).unwrap();
        std::os::unix::fs::symlink(&info_out, root.join("source copy 2.info")).unwrap();
        let copy = shelf.duplicate(&entry("source.pgn")).unwrap();
        assert_eq!(copy, entry("source copy 3.pgn"));
        assert!(!pgn_out.exists());
        assert!(!info_out.exists());
    }
    #[cfg(not(unix))]
    {
        let _ = shelf;
    }
}

#[test]
fn move_refuses_stray_sidecar_when_source_has_none() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let folder = shelf
        .create_folder(&NewFolder {
            parent: EntryPath::root(),
            name: "folder".to_owned(),
        })
        .unwrap();
    fs::write(root.join("one.pgn"), "1. e4 *").unwrap();
    fs::write(root.join("folder/one.info"), "{}").unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry {
            path: entry("one.pgn"),
            target_folder: folder,
        }),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("one.pgn").is_file());
    assert!(!root.join("folder/one.pgn").exists());
}

#[test]
fn clear_cache_removes_entries_after_delete_and_rename() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, _) = trash_shelf(root, TrashMode::Move);
    create(&shelf, "one", FileKind::Game, "GAME");
    create(&shelf, "two", FileKind::Game, "GAME");
    shelf.list(count_marked).unwrap();
    let cached = shelf.counts.lock().unwrap().len();
    assert_eq!(cached, 2);
    shelf
        .rename(&RenameEntry {
            path: entry("one.pgn"),
            new_name: "renamed".to_owned(),
        })
        .unwrap();
    shelf.delete(&entry("two.pgn")).unwrap();
    assert!(shelf.counts.lock().unwrap().is_empty());
}
