use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use kingfisher_app::browse_files::{
    BrowseError, EntryPath, EntryStatus, FileBrowser, FileKind, FileName, FileShelf, ModifiedTime,
    MoveEntry, NewFile, NewFolder, RenameEntry,
};
use kingfisher_app::name_file::MAX_NAME_BYTES;
use serde_json::Value;

use super::create_entries::{
    CopyOutcome, remove_created, rollback_created, write_copy_info, write_new,
};
use super::edit_info::load_object;
use super::list_entries::{FolderListing, classify_read_error, listed_folder};
use super::resolve_entry::{
    cached_count, clear_cache, destination_blocked, map_io_error, map_write_error,
    rename_no_clobber, sidecar_present, store_count,
};
use super::send_trash::{SystemTrash, TrashFailure, TrashSender};
use super::*;
use crate::write_atomically::{Expected, WriteError, read_with_stamp};

thread_local! {
    /// Per thread, because the tests run in parallel.
    static COUNT_CALLS: Cell<usize> = const { Cell::new(0) };
}

fn shelf(root: &Path) -> DiskShelf {
    DiskShelf::new(root).unwrap()
}

fn entry(value: &str) -> EntryPath {
    EntryPath::from_path(PathBuf::from(value)).unwrap()
}

fn file_name(name: &str) -> FileName {
    FileName::file(name).unwrap()
}

fn folder_name(name: &str) -> FileName {
    FileName::new(name).unwrap()
}

fn new_file_request(name: &str, kind: FileKind, contents: Option<&str>) -> NewFile {
    NewFile::new(EntryPath::root(), file_name(name), kind, contents).unwrap()
}

fn create(shelf: &DiskShelf, name: &str, kind: FileKind, contents: &str) -> EntryPath {
    shelf
        .create_file(&new_file_request(name, kind, Some(contents)))
        .unwrap()
}

fn count_lines(reader: &mut dyn BufRead) -> io::Result<u64> {
    let mut count = 0;
    for line in reader.lines() {
        if line? == "GAME" {
            count += 1;
        }
    }
    Ok(count)
}

fn count_marked(reader: &mut dyn BufRead) -> io::Result<u64> {
    COUNT_CALLS.set(COUNT_CALLS.get() + 1);
    count_lines(reader)
}

fn sidecar(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}.info"))
}

fn write_info(root: &Path, name: &str, text: &str) {
    fs::write(sidecar(root, name), text).unwrap();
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
fn constructor_creates_missing_root_and_rejects_files() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("documents");
    let opened = DiskShelf::new(&missing).unwrap();
    assert!(missing.is_dir());
    assert!(opened.list().unwrap().is_empty());
    let file = temp.path().join("file");
    fs::write(&file, "x").unwrap();
    assert!(matches!(
        DiskShelf::new(&file),
        Err(BrowseError::NotRegularFile)
    ));
}

#[cfg(unix)]
#[test]
fn constructor_follows_a_root_symbolic_link_and_rejects_dangling_ones() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    make_dir(&real);
    let link = temp.path().join("documents-link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let shelf = DiskShelf::new(&link).unwrap();
    let created = create(&shelf, "game", FileKind::Game, "GAME");
    assert_eq!(created, entry("game.pgn"));
    assert!(real.join("game.pgn").is_file());
    let dangling = temp.path().join("dangling-root");
    std::os::unix::fs::symlink(temp.path().join("missing"), &dangling).unwrap();
    assert!(matches!(
        DiskShelf::new(&dangling),
        Err(BrowseError::NotRegularFile)
    ));
}

#[test]
fn root_under_a_file_fails_construction_with_kind() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("file");
    fs::write(&file, "x").unwrap();
    let result = DiskShelf::new(file.join("child"));
    assert!(matches!(
        result,
        Err(BrowseError::Io(_)) | Err(BrowseError::NotFound)
    ));
}

#[test]
fn list_skips_hidden_and_non_pgn_and_leaves_counts_empty() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "game", FileKind::Game, "GAME\nGAME");
    make_dir(&root.join("openings"));
    fs::write(root.join(".hidden.pgn"), "GAME").unwrap();
    make_dir(&root.join(".hidden-folder"));
    fs::write(root.join(".hidden-folder/inside.pgn"), "GAME").unwrap();
    fs::write(root.join("notes.txt"), "not a game").unwrap();
    let entries = shelf.list().unwrap();
    let mut names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["game", "openings"]);
    let game = entries.iter().find(|entry| entry.name == "game").unwrap();
    let openings = entries
        .iter()
        .find(|entry| entry.name == "openings")
        .unwrap();
    assert_eq!(game.game_count, None);
    assert_eq!(game.status, EntryStatus::Readable);
    assert_eq!(openings.kind, FileKind::Folder);
    assert_eq!(openings.status, EntryStatus::Readable);
}

#[cfg(unix)]
#[test]
fn list_shows_followed_file_links_and_skips_linked_folders() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("target.pgn"), "GAME\nGAME").unwrap();
    make_dir(&root.join("real-folder"));
    fs::write(root.join("real-folder/child.pgn"), "GAME").unwrap();
    std::os::unix::fs::symlink(root.join("target.pgn"), root.join("linked.pgn")).unwrap();
    fs::write(root.join("not-a-pgn.txt"), "x").unwrap();
    std::os::unix::fs::symlink(root.join("not-a-pgn.txt"), root.join("wrong-target.pgn")).unwrap();
    std::os::unix::fs::symlink(root.join("target.pgn"), root.join("wrong-name.txt")).unwrap();
    std::os::unix::fs::symlink(root.join("real-folder"), root.join("linked-folder")).unwrap();
    std::os::unix::fs::symlink(root.join("missing.pgn"), root.join("broken.pgn")).unwrap();
    fs::write(root.join("target-info"), r#"{"type":"game","tags":[]}"#).unwrap();
    std::os::unix::fs::symlink(root.join("target-info"), root.join("target.info")).unwrap();
    let entries = shelf.list().unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert!(names.contains(&"target"));
    assert!(names.contains(&"real-folder"));
    assert!(names.contains(&"linked"));
    assert!(!names.contains(&"linked-folder"));
    assert!(!names.contains(&"broken"));
    let linked = entries.iter().find(|entry| entry.name == "linked").unwrap();
    assert_eq!(linked.path, entry("linked.pgn"));
    assert_eq!(shelf.count_games(&linked.path, &count_lines).unwrap(), 2);
    let target = entries.iter().find(|entry| entry.name == "target").unwrap();
    assert_eq!(target.kind, FileKind::Game);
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
    let entries = shelf.list().unwrap();
    let find = |name: &str| entries.iter().find(|entry| entry.name == name).unwrap();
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
fn folder_error_classification_separates_missing_and_unreadable() {
    assert!(matches!(
        classify_read_error(io::ErrorKind::NotFound),
        FolderListing::Missing
    ));
    assert!(matches!(
        classify_read_error(io::ErrorKind::PermissionDenied),
        FolderListing::Unreadable
    ));
    assert!(matches!(
        classify_read_error(io::ErrorKind::Other),
        FolderListing::Unreadable
    ));
}

#[cfg(unix)]
#[test]
fn list_marks_an_unreadable_folder_when_permissions_deny_reading() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let hinted = root.join("locked");
    make_dir(&hinted);
    fs::set_permissions(&hinted, fs::Permissions::from_mode(0o000)).unwrap();
    let entries = shelf(root).list().unwrap();
    let folder = entries.iter().find(|entry| entry.name == "locked").unwrap();
    let readable = fs::read_dir(&hinted).is_ok();
    let expected = if readable {
        EntryStatus::Readable
    } else {
        EntryStatus::Unreadable
    };
    assert_eq!(folder.status, expected);
    fs::set_permissions(&hinted, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn count_games_streams_and_caches_by_size_and_modification_time() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("game.pgn"), "GAME\nGAME").unwrap();
    let shelf = shelf(root);
    COUNT_CALLS.set(0);
    assert_eq!(
        shelf
            .count_games(&entry("game.pgn"), &count_marked)
            .unwrap(),
        2
    );
    assert_eq!(
        shelf
            .count_games(&entry("game.pgn"), &count_marked)
            .unwrap(),
        2
    );
    assert_eq!(COUNT_CALLS.get(), 1);
    assert_eq!(shelf.list().unwrap()[0].game_count, Some(2));
    fs::write(root.join("game.pgn"), "GAME\nGAME\nGAME").unwrap();
    assert_eq!(shelf.list().unwrap()[0].game_count, None);
    assert_eq!(
        shelf
            .count_games(&entry("game.pgn"), &count_marked)
            .unwrap(),
        3
    );
    assert_eq!(COUNT_CALLS.get(), 2);
}

#[test]
fn count_games_recounts_when_only_modification_time_changes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("game.pgn");
    fs::write(&path, "GAME").unwrap();
    let shelf = shelf(root);
    COUNT_CALLS.set(0);
    assert_eq!(
        shelf
            .count_games(&entry("game.pgn"), &count_marked)
            .unwrap(),
        1
    );
    fs::write(&path, "XXXX").unwrap();
    let file = File::options().write(true).open(&path).unwrap();
    let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    file.set_times(fs::FileTimes::new().set_modified(changed))
        .unwrap();
    assert_eq!(
        shelf
            .count_games(&entry("game.pgn"), &count_marked)
            .unwrap(),
        0
    );
    assert_eq!(COUNT_CALLS.get(), 2);
}

#[test]
fn count_games_rejects_missing_folders_and_reports_counter_errors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    assert_eq!(
        shelf.count_games(&entry("missing.pgn"), &count_lines),
        Err(BrowseError::NotFound)
    );
    make_dir(&root.join("folder"));
    assert_eq!(
        shelf.count_games(&entry("folder"), &count_lines),
        Err(BrowseError::NotRegularFile)
    );
    fs::write(root.join("game.pgn"), "GAME").unwrap();
    fn fail(_: &mut dyn BufRead) -> io::Result<u64> {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
    }
    assert_eq!(
        shelf.count_games(&entry("game.pgn"), &fail),
        Err(BrowseError::PermissionDenied)
    );
}

#[test]
fn list_defaults_for_missing_directory_and_sidecar_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for name in ["dir-sidecar", "missing-type", "null-tags"] {
        fs::write(root.join(format!("{name}.pgn")), "GAME").unwrap();
    }
    make_dir(&root.join("dir-sidecar.info"));
    write_info(root, "missing-type", r#"{"tags":["x"]}"#);
    write_info(root, "null-tags", r#"{"type":"game","tags":null}"#);
    let shelf = shelf(root);
    let entries = shelf.list().unwrap();
    for name in [
        "dir-sidecar",
        "missing-type",
        "null-tags",
        "dir-sidecar.info",
    ] {
        let found = entries.iter().find(|entry| entry.name == name).unwrap();
        if name.ends_with(".info") {
            assert_eq!(found.kind, FileKind::Folder);
        } else {
            assert_eq!(found.kind, FileKind::Other, "{name}");
            assert!(found.tags.is_empty(), "{name}");
        }
    }
}

#[test]
fn create_file_writes_contents_unchanged_and_old_sidecar_format() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let request = new_file_request(" study.pgn ", FileKind::Repertoire, Some(" 1. e4 * "));
    let path = shelf.create_file(&request).unwrap();
    assert_eq!(path, entry("study.pgn"));
    assert_eq!(
        fs::read_to_string(root.join("study.pgn")).unwrap(),
        " 1. e4 * "
    );
    assert_eq!(
        fs::read_to_string(root.join("study.info")).unwrap(),
        r#"{"type":"repertoire","tags":[]}"#
    );
}

#[test]
fn create_file_default_text_ends_with_newline() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    shelf
        .create_file(&new_file_request("blank", FileKind::Game, None))
        .unwrap();
    let content = fs::read_to_string(root.join("blank.pgn")).unwrap();
    assert!(content.starts_with("[Event \"?\"]"));
    assert!(content.contains("[Result \"*\"]"));
    assert!(content.ends_with('\n'));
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
}

#[cfg(unix)]
#[test]
fn create_file_refuses_symlink_targets_including_dangling_links() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let outside = temp.path().join("outside");
    fs::write(&outside, "keep").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("linked.pgn")).unwrap();
    assert_eq!(
        shelf.create_file(&new_file_request("linked", FileKind::Game, Some("new"))),
        Err(BrowseError::AlreadyExists)
    );
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
    let dangling = temp.path().join("outside-dangling");
    std::os::unix::fs::symlink(&dangling, root.join("dangling.info")).unwrap();
    assert_eq!(
        shelf.create_file(&new_file_request("dangling", FileKind::Game, Some("new"))),
        Err(BrowseError::AlreadyExists)
    );
    assert!(!dangling.exists());
    assert!(!root.join("dangling.pgn").exists());
}

#[test]
fn create_file_rejects_missing_parents_and_reports_kinds() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let missing_parent =
        NewFile::new(entry("missing"), file_name("game"), FileKind::Game, None).unwrap();
    assert_eq!(
        shelf.create_file(&missing_parent),
        Err(BrowseError::NotFound)
    );
    fs::write(root.join("plain"), "x").unwrap();
    let file_parent =
        NewFile::new(entry("plain"), file_name("game"), FileKind::Game, None).unwrap();
    assert_eq!(
        shelf.create_file(&file_parent),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(
        NewFile::new(EntryPath::root(), file_name("game"), FileKind::Folder, None),
        Err(BrowseError::InvalidKind)
    );
}

#[test]
fn create_file_rolls_back_pgn_when_sidecar_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    // A folder is in the place of the second file.
    make_dir(&root.join("taken.info"));
    let result = shelf.create_file(&new_file_request("taken", FileKind::Game, Some("1. e4 *")));
    assert!(result.is_err());
    assert!(!root.join("taken.pgn").exists());
    assert!(root.join("taken.info").is_dir());
}

#[test]
fn the_longest_allowed_name_can_be_created_renamed_and_copied() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let (first, second) = ("s".repeat(MAX_NAME_BYTES), "t".repeat(MAX_NAME_BYTES));
    let created = create(&shelf, &first, FileKind::Repertoire, "1. e4 *");
    let renamed = shelf
        .rename(&RenameEntry::new(created, file_name(&second)))
        .unwrap();
    assert!(root.join(format!("{second}.pgn")).is_file());
    assert!(root.join(format!("{second}.info")).is_file());
    let copy = shelf.duplicate(&renamed);
    assert!(copy.is_ok(), "{copy:?}");
}

#[test]
fn create_folder_creates_one_level_without_overwriting() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let created = shelf
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("  open  ")))
        .unwrap();
    assert_eq!(created, entry("open"));
    assert!(root.join("open").is_dir());
    assert_eq!(
        shelf.create_folder(&NewFolder::new(EntryPath::root(), folder_name("open"))),
        Err(BrowseError::AlreadyExists)
    );
    fs::write(root.join("file"), "x").unwrap();
    assert_eq!(
        shelf.create_folder(&NewFolder::new(EntryPath::root(), folder_name("file"))),
        Err(BrowseError::AlreadyExists)
    );
    let nested = shelf
        .create_folder(&NewFolder::new(entry("open"), folder_name("child")))
        .unwrap();
    assert_eq!(nested, entry("open/child"));
    let missing = NewFolder::new(entry("missing"), folder_name("child"));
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
    assert_eq!(
        shelf.duplicate(&entry("study.pgn")).unwrap(),
        entry("study copy.pgn")
    );
    assert_eq!(
        shelf.duplicate(&entry("study.pgn")).unwrap(),
        entry("study copy 2.pgn")
    );
    assert_eq!(
        shelf.duplicate(&entry("study.pgn")).unwrap(),
        entry("study copy 3.pgn")
    );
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
    assert_eq!(
        shelf.duplicate(&entry("plain.pgn")).unwrap(),
        entry("plain copy 3.pgn")
    );
    assert_eq!(
        fs::read_to_string(root.join("plain copy.pgn")).unwrap(),
        "keep"
    );
    assert!(!root.join("plain copy 3.info").exists());
}

#[test]
fn duplicate_retries_when_source_with_sidecar_hits_existing_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Game, "1. e4 *");
    fs::write(sidecar(root, "study copy"), "stray").unwrap();
    assert_eq!(
        shelf.duplicate(&entry("study.pgn")).unwrap(),
        entry("study copy 2.pgn")
    );
    assert!(!root.join("study copy.pgn").exists());
    assert_eq!(
        fs::read_to_string(sidecar(root, "study copy")).unwrap(),
        "stray"
    );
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
}

#[cfg(unix)]
#[test]
fn duplicate_skips_symlink_targets_without_following_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("source.pgn"), "1. d4 *").unwrap();
    fs::write(root.join("source.info"), r#"{"type":"game","tags":[]}"#).unwrap();
    let pgn_out = temp.path().join("outside-pgn");
    let info_out = temp.path().join("outside-info");
    std::os::unix::fs::symlink(&pgn_out, root.join("source copy.pgn")).unwrap();
    std::os::unix::fs::symlink(&info_out, root.join("source copy 2.info")).unwrap();
    assert_eq!(
        shelf.duplicate(&entry("source.pgn")).unwrap(),
        entry("source copy 3.pgn")
    );
    assert!(!pgn_out.exists());
    assert!(!info_out.exists());
}

#[test]
fn helper_writers_report_collisions_and_errors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let existing = root.join("file.pgn");
    fs::write(&existing, "old").unwrap();
    assert!(!write_new(&existing, b"new").unwrap());
    assert!(matches!(
        write_new(&root.join("missing").join("x"), b"x"),
        Err(BrowseError::NotFound | BrowseError::Io(_))
    ));
    assert!(matches!(
        write_copy_info(
            &existing,
            &root.join("missing").join("x.info"),
            b"x",
            &entry("file.pgn")
        ),
        Err(BrowseError::NotFound | BrowseError::Io(_))
    ));
}

#[test]
fn write_copy_info_cleans_up_pgn_when_sidecar_collides_or_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("file.pgn");
    fs::write(&file, "x").unwrap();
    let existing_info = root.join("existing.info");
    fs::write(&existing_info, "taken").unwrap();
    assert_eq!(
        write_copy_info(&file, &existing_info, b"{}", &entry("file.pgn")),
        Ok(CopyOutcome::Retry)
    );
    assert!(!file.exists());
    fs::write(&file, "x").unwrap();
    assert!(matches!(
        write_copy_info(
            &file,
            &root.join("bad").join("x.info"),
            b"{}",
            &entry("file.pgn")
        ),
        Err(BrowseError::NotFound | BrowseError::Io(_))
    ));
    assert!(!file.exists());
}

#[test]
fn remove_created_and_rollback_handle_partial_states() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let directory = root.join("dir");
    make_dir(&directory);
    assert_eq!(
        remove_created(&directory, &entry("dir")),
        Err(BrowseError::Partial {
            kept: vec![entry("dir")]
        })
    );
    assert_eq!(remove_created(&root.join("gone"), &entry("gone")), Ok(()));
    let file = root.join("file.pgn");
    fs::write(&file, "x").unwrap();
    assert_eq!(
        rollback_created(&file, entry("file.pgn"), BrowseError::ReadOnly),
        BrowseError::ReadOnly
    );
    assert_eq!(
        rollback_created(&directory, entry("dir"), BrowseError::ReadOnly),
        BrowseError::Partial {
            kept: vec![entry("dir")]
        }
    );
}

#[test]
fn rename_file_moves_sidecar_and_preserves_unknown_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Repertoire, "1. e4 *");
    let info = r#"{"type":"repertoire","tags":["open"],"extra":7}"#;
    write_info(root, "study", info);
    let renamed = shelf
        .rename(&RenameEntry::new(
            entry("study.pgn"),
            file_name("renamed.pgn"),
        ))
        .unwrap();
    assert_eq!(renamed, entry("renamed.pgn"));
    assert!(!root.join("study.pgn").exists());
    assert!(!root.join("study.info").exists());
    assert_eq!(
        fs::read_to_string(root.join("renamed.pgn")).unwrap(),
        "1. e4 *"
    );
    assert_eq!(fs::read_to_string(root.join("renamed.info")).unwrap(), info);
}

#[test]
fn rename_file_same_name_is_noop_and_missing_sidecar_is_allowed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("plain.pgn"), "1. d4 *").unwrap();
    assert_eq!(
        shelf
            .rename(&RenameEntry::new(entry("plain.pgn"), file_name("plain")))
            .unwrap(),
        entry("plain.pgn")
    );
    assert_eq!(
        shelf
            .rename(&RenameEntry::new(entry("plain.pgn"), file_name("next")))
            .unwrap(),
        entry("next.pgn")
    );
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
        shelf.rename(&RenameEntry::new(entry("first.pgn"), file_name("second"))),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("first.pgn").is_file());
    assert!(root.join("first.info").is_file());
    fs::write(root.join("other.info"), "{}").unwrap();
    assert_eq!(
        shelf.rename(&RenameEntry::new(entry("first.pgn"), file_name("other"))),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("first.pgn").is_file());
    assert!(!root.join("other.pgn").exists());
}

#[test]
fn destination_decisions_use_file_identity() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let one = root.join("one");
    let two = root.join("two");
    fs::write(&one, "x").unwrap();
    fs::write(&two, "y").unwrap();
    assert!(!destination_blocked(&one, &root.join("missing")));
    assert!(destination_blocked(&one, &two));
    assert!(!destination_blocked(&one, &one));
    assert_eq!(
        rename_no_clobber(&one, &two),
        Err(BrowseError::AlreadyExists)
    );
    assert_eq!(rename_no_clobber(&one, &one), Ok(()));
}

#[test]
fn rename_folder_and_reject_root_and_missing_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    make_dir(&root.join("folder"));
    fs::write(root.join("folder/child.pgn"), "1. e4 *").unwrap();
    assert_eq!(
        shelf
            .rename(&RenameEntry::new(entry("folder"), folder_name("renamed")))
            .unwrap(),
        entry("renamed")
    );
    assert!(root.join("renamed/child.pgn").is_file());
    assert_eq!(
        shelf
            .rename(&RenameEntry::new(entry("renamed"), folder_name("renamed")))
            .unwrap(),
        entry("renamed")
    );
    make_dir(&root.join("other"));
    assert_eq!(
        shelf.rename(&RenameEntry::new(entry("renamed"), folder_name("other"))),
        Err(BrowseError::AlreadyExists)
    );
    assert_eq!(
        shelf.rename(&RenameEntry::new(EntryPath::root(), folder_name("x"))),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.rename(&RenameEntry::new(entry("missing.pgn"), file_name("x"))),
        Err(BrowseError::NotFound)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn rename_rolls_back_pgn_when_sidecar_target_is_too_long() {
    const LONGEST_PATH: usize = 4095;
    let temp = tempfile::tempdir().unwrap();
    // The new path fits with ".pgn" but not with the longer ".info".
    let name = "t".repeat(200);
    let file = format!("/{name}.pgn");
    let mut root = temp.path().canonicalize().unwrap();
    while root.as_os_str().len() + 250 + file.len() < LONGEST_PATH {
        root.push("d".repeat(200));
    }
    let rest = LONGEST_PATH - file.len() - root.as_os_str().len() - 1;
    root.push("d".repeat(rest));
    fs::create_dir_all(&root).unwrap();
    let shelf = shelf(&root);
    fs::write(root.join("study.pgn"), "1. e4 *").unwrap();
    fs::write(root.join("study.info"), "{}").unwrap();
    let result = shelf.rename(&RenameEntry::new(entry("study.pgn"), file_name(&name)));
    assert!(matches!(result, Err(BrowseError::Io(_))), "{result:?}");
    assert!(root.join("study.pgn").is_file());
    assert!(root.join("study.info").is_file());
    assert!(!root.join(format!("{name}.pgn")).exists());
}

#[cfg(unix)]
#[test]
fn rename_rejects_symlink_source_and_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    fs::write(root.join("target.pgn"), "1. e4 *").unwrap();
    std::os::unix::fs::symlink(root.join("target.pgn"), root.join("link.pgn")).unwrap();
    assert_eq!(
        shelf.rename(&RenameEntry::new(entry("link.pgn"), file_name("new"))),
        Err(BrowseError::NotRegularFile)
    );
    let source = create(&shelf, "source", FileKind::Game, "1. e4 *");
    let info = root.join("source.info");
    fs::remove_file(&info).unwrap();
    fs::write(root.join("real.info"), "{}").unwrap();
    std::os::unix::fs::symlink(root.join("real.info"), &info).unwrap();
    assert_eq!(
        shelf
            .rename(&RenameEntry::new(source, file_name("new")))
            .unwrap(),
        entry("new.pgn")
    );
    assert!(
        root.join("new.info")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn move_file_moves_sidecar_and_returns_new_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "study", FileKind::Puzzle, "1. c4 *");
    write_info(root, "study", r#"{"type":"puzzle","tags":["t"],"x":1}"#);
    let target = shelf
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("archive")))
        .unwrap();
    let moved = shelf
        .move_entry(&MoveEntry::new(entry("study.pgn"), target))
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
        shelf
            .move_entry(&MoveEntry::new(entry("plain.pgn"), EntryPath::root()))
            .unwrap(),
        entry("plain.pgn")
    );
    let target = shelf
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("archive")))
        .unwrap();
    assert_eq!(
        shelf
            .move_entry(&MoveEntry::new(entry("plain.pgn"), target))
            .unwrap(),
        entry("archive/plain.pgn")
    );
    assert!(!root.join("archive/plain.info").exists());
}

#[test]
fn move_folder_rejects_moving_into_itself_or_a_child() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    make_dir(&root.join("a/b"));
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("a"), entry("a/b"))),
        Err(BrowseError::InvalidMove)
    );
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("a"), entry("a"))),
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
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("c")))
        .unwrap();
    assert_eq!(
        shelf
            .move_entry(&MoveEntry::new(entry("a"), c.clone()))
            .unwrap(),
        entry("c/a")
    );
    assert!(root.join("c/a/b").is_dir());
    assert_eq!(
        shelf
            .move_entry(&MoveEntry::new(entry("c/a/b"), c))
            .unwrap(),
        entry("c/b")
    );
    let d = shelf
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("d")))
        .unwrap();
    make_dir(&root.join("d/b"));
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("c/b"), d)),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("c/b").is_dir());
}

#[test]
fn move_refuses_stray_sidecar_when_source_has_none() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    let folder = shelf
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("folder")))
        .unwrap();
    fs::write(root.join("one.pgn"), "1. e4 *").unwrap();
    fs::write(root.join("folder/one.info"), "{}").unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("one.pgn"), folder)),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("one.pgn").is_file());
    assert!(!root.join("folder/one.pgn").exists());
}

#[test]
fn move_rejects_root_missing_target_and_file_conflicts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "one", FileKind::Game, "1. e4 *");
    create(&shelf, "two", FileKind::Game, "1. d4 *");
    let folder = shelf
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("folder")))
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(EntryPath::root(), folder.clone())),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("one.pgn"), entry("missing"))),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("one.pgn"), entry("two.pgn"))),
        Err(BrowseError::NotRegularFile)
    );
    shelf
        .create_file(&NewFile::new(folder.clone(), file_name("one"), FileKind::Game, None).unwrap())
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("one.pgn"), folder)),
        Err(BrowseError::AlreadyExists)
    );
    assert!(root.join("one.pgn").is_file());
}

#[cfg(unix)]
#[test]
fn move_rejects_target_folder_that_is_a_symbolic_link() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "file", FileKind::Game, "1. e4 *");
    make_dir(&root.join("real"));
    std::os::unix::fs::symlink(root.join("real"), root.join("linked")).unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("file.pgn"), entry("linked"))),
        Err(BrowseError::NotRegularFile)
    );
    assert!(root.join("file.pgn").is_file());
}

#[test]
fn renaming_a_folder_remaps_browser_expansion_and_selection() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    create(&shelf, "game", FileKind::Game, "GAME");
    make_dir(&root.join("openings/nested"));
    fs::write(root.join("openings/nested/study.pgn"), "GAME").unwrap();
    let mut browser = FileBrowser::new();
    browser.set_entries(shelf.list().unwrap());
    browser.set_expanded(&entry("openings"), true);
    browser.set_expanded(&entry("openings/nested"), true);
    browser.select(&entry("openings/nested/study.pgn"));
    let moved = shelf
        .rename(&RenameEntry::new(entry("openings"), folder_name("archive")))
        .unwrap();
    browser.replace_path(&entry("openings"), &moved);
    browser.set_entries(shelf.list().unwrap());
    assert!(browser.is_expanded(&entry("archive")));
    assert!(browser.is_expanded(&entry("archive/nested")));
    assert_eq!(browser.selected(), Some(&entry("archive/nested/study.pgn")));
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
    assert_eq!(
        rollback_relocation(&source, &dest, BrowseError::ReadOnly),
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
        shelf.rename(&RenameEntry::new(entry("socket"), file_name("renamed"))),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(
        shelf.set_kind(&entry("socket"), FileKind::Game),
        Err(BrowseError::NotRegularFile)
    );
    let folder = shelf
        .create_folder(&NewFolder::new(EntryPath::root(), folder_name("folder")))
        .unwrap();
    assert_eq!(
        shelf.move_entry(&MoveEntry::new(entry("socket"), folder)),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(
        shelf.delete(&entry("socket")),
        Err(BrowseError::NotRegularFile)
    );
    drop(socket);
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
    assert_eq!(
        calls[0],
        vec![root.join("game.pgn"), root.join("game.info")]
    );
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
    let value: Value = serde_json::from_slice(&fs::read(sidecar(root, "plain")).unwrap()).unwrap();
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

#[test]
fn load_object_uses_the_stamp_read_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let info = root.join("game.info");
    fs::write(&info, r#"{"type":"game","tags":[]}"#).unwrap();
    let (object, expected) = load_object(&info).unwrap();
    let (_, stamp) = read_with_stamp(&info).unwrap();
    assert_eq!(object["type"], "game");
    assert_eq!(expected, Expected::Unchanged(stamp));
    assert_eq!(
        load_object(&root.join("missing.info")).unwrap().1,
        Expected::Missing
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
    assert!(shelf.list().unwrap().is_empty());
    assert!(root.is_dir());
    fs::remove_dir_all(root).unwrap();
    fs::write(root, "x").unwrap();
    assert_eq!(shelf.list(), Err(BrowseError::NotRegularFile));
}

#[test]
fn clear_cache_removes_entries_after_delete_and_rename() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (shelf, _) = trash_shelf(root, TrashMode::Move);
    create(&shelf, "one", FileKind::Game, "GAME");
    create(&shelf, "two", FileKind::Game, "GAME");
    assert_eq!(
        shelf.count_games(&entry("one.pgn"), &count_lines).unwrap(),
        1
    );
    assert_eq!(
        shelf.count_games(&entry("two.pgn"), &count_lines).unwrap(),
        1
    );
    assert_eq!(shelf.counts.lock().unwrap().len(), 2);
    shelf
        .rename(&RenameEntry::new(entry("one.pgn"), file_name("renamed")))
        .unwrap();
    shelf.delete(&entry("two.pgn")).unwrap();
    assert!(shelf.counts.lock().unwrap().is_empty());
}

#[test]
fn cache_recovers_from_poisoned_lock() {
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
    let path = temp.path().join("game.pgn");
    clear_cache(&shelf, &path);
    let stamp = CountStamp {
        size: 10,
        modified: Some(SystemTime::UNIX_EPOCH),
    };
    store_count(&shelf, &path, stamp, 3);
    assert_eq!(cached_count(&shelf, &path, stamp), Some(3));
    let bigger = CountStamp { size: 11, ..stamp };
    assert_eq!(cached_count(&shelf, &path, bigger), None);
    let touched = CountStamp {
        modified: None,
        ..stamp
    };
    assert_eq!(cached_count(&shelf, &path, touched), None);
}

#[test]
fn a_full_disk_and_a_used_up_quota_mean_no_space() {
    for full in [io::ErrorKind::StorageFull, io::ErrorKind::QuotaExceeded] {
        assert_eq!(map_io_error(full.into()), BrowseError::NoSpace);
    }
}

#[test]
fn error_mapping_covers_each_kind() {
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
        BrowseError::PermissionDenied
    );
    assert_eq!(
        map_io_error(io::Error::from(io::ErrorKind::InvalidInput)),
        BrowseError::Io(io::ErrorKind::InvalidInput)
    );
    assert_eq!(
        map_write_error(WriteError::AlreadyExists),
        BrowseError::AlreadyExists
    );
    assert_eq!(
        map_write_error(WriteError::ChangedElsewhere),
        BrowseError::ChangedElsewhere
    );
    assert_eq!(map_write_error(WriteError::ReadOnly), BrowseError::ReadOnly);
    assert_eq!(
        map_write_error(WriteError::Io(io::Error::from(io::ErrorKind::StorageFull))),
        BrowseError::NoSpace
    );
}

#[test]
fn sidecar_presence_follows_links_and_maps_errors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let target = root.join("target");
    fs::write(&target, "x").unwrap();
    let link = root.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    #[cfg(not(unix))]
    fs::copy(&target, &link).unwrap();
    assert_eq!(sidecar_present(&link), Ok(true));
    make_dir(&root.join("folder"));
    assert_eq!(
        sidecar_present(&root.join("folder")),
        Err(BrowseError::NotRegularFile)
    );
    assert_eq!(sidecar_present(&root.join("missing")), Ok(false));
    let too_long = root.join("x".repeat(300));
    assert!(matches!(
        sidecar_present(&too_long),
        Err(BrowseError::Io(_))
    ));
}

#[test]
fn listed_folder_handles_missing_and_unreadable_directories() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let shelf = shelf(root);
    assert!(
        listed_folder(
            &shelf,
            &EntryPath::root(),
            "missing".to_owned(),
            &root.join("missing")
        )
        .is_none()
    );
    let file = root.join("file");
    fs::write(&file, "x").unwrap();
    let folder = listed_folder(&shelf, &EntryPath::root(), "file".to_owned(), &file).unwrap();
    assert_eq!(folder.kind, FileKind::Folder);
    assert_eq!(folder.status, EntryStatus::Unreadable);
    assert!(folder.children.is_empty());
}

#[test]
fn count_games_rejects_root_path() {
    let temp = tempfile::tempdir().unwrap();
    let shelf = shelf(temp.path());
    assert_eq!(
        shelf.count_games(&EntryPath::root(), &count_lines),
        Err(BrowseError::NotFound)
    );
}

#[cfg(unix)]
#[test]
fn list_skips_non_regular_pgn_entries() {
    use std::os::unix::net::UnixListener;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let socket = UnixListener::bind(root.join("socket.pgn")).unwrap();
    let entries = shelf(root).list().unwrap();
    assert!(entries.is_empty());
    drop(socket);
}

#[test]
fn a_linked_file_shows_the_date_of_its_games_and_needs_the_ending_of_one() {
    let temp = tempfile::tempdir().unwrap();
    let games = temp.path().join("games.pgn");
    fs::write(&games, "GAME").unwrap();
    let root = temp.path().join("root");
    let shelf = shelf(&root);
    std::os::unix::fs::symlink(&games, root.join("linked.pgn")).unwrap();
    std::os::unix::fs::symlink(&games, root.join("linked.txt")).unwrap();
    let entries = shelf.list().unwrap();
    let changed = fs::metadata(&games).unwrap().modified().unwrap();
    let dates: Vec<_> = entries.iter().map(|entry| entry.modified).collect();
    assert_eq!(dates, [ModifiedTime::from_system_time(changed)]);
    assert!(dates[0].is_some());
}
