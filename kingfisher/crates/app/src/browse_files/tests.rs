use std::path::PathBuf;

use super::*;
use std::path::Path;
use std::sync::Arc;

use crate::browse_files::{FileChange, FilesSession, ROOT_KEY, load_root, save_root};
use crate::remember_choice::{ChoiceStore, Next};

fn path(value: &str) -> EntryPath {
    EntryPath::from_path(PathBuf::from(value)).unwrap()
}

fn file_at(location: &str, name: &str, kind: FileKind) -> FileEntry {
    FileEntry {
        path: path(location),
        name: name.to_owned(),
        kind,
        tags: Vec::new(),
        game_count: None,
        status: EntryStatus::Readable,
        modified: None,
        children: Vec::new(),
    }
}

fn folder_at(location: &str, name: &str, children: Vec<FileEntry>) -> FileEntry {
    FileEntry {
        path: path(location),
        name: name.to_owned(),
        kind: FileKind::Folder,
        tags: Vec::new(),
        game_count: None,
        status: EntryStatus::Readable,
        modified: None,
        children,
    }
}

fn sample_entries() -> Vec<FileEntry> {
    vec![
        file_at("zeta.pgn", "zeta", FileKind::Game),
        folder_at(
            "openings",
            "openings",
            vec![
                file_at("openings/rep.pgn", "rep", FileKind::Repertoire),
                folder_at(
                    "openings/nested",
                    "nested",
                    vec![file_at(
                        "openings/nested/puzzle.pgn",
                        "puzzle",
                        FileKind::Puzzle,
                    )],
                ),
            ],
        ),
        file_at("alpha.pgn", "alpha", FileKind::Other),
        folder_at("empty", "empty", Vec::new()),
    ]
}

#[test]
fn file_kind_round_trips_persisted_names() {
    assert_eq!(FileKind::Folder.as_str(), "folder");
    assert_eq!(FileKind::Game.as_str(), "game");
    assert_eq!(FileKind::Repertoire.as_str(), "repertoire");
    assert_eq!(FileKind::Tournament.as_str(), "tournament");
    assert_eq!(FileKind::Puzzle.as_str(), "puzzle");
    assert_eq!(FileKind::Other.as_str(), "other");
}

#[test]
fn file_kind_parses_known_and_rejects_unknown_names() {
    assert_eq!(FileKind::from_name("folder"), Some(FileKind::Folder));
    assert_eq!(FileKind::from_name("game"), Some(FileKind::Game));
    assert_eq!(
        FileKind::from_name("repertoire"),
        Some(FileKind::Repertoire)
    );
    assert_eq!(
        FileKind::from_name("tournament"),
        Some(FileKind::Tournament)
    );
    assert_eq!(FileKind::from_name("puzzle"), Some(FileKind::Puzzle));
    assert_eq!(FileKind::from_name("other"), Some(FileKind::Other));
    assert_eq!(FileKind::from_name("unknown"), None);
    assert_eq!(FileKind::FILE_KINDS.len(), 5);
}

#[test]
fn file_names_are_trimmed_and_allow_unicode_and_punctuation() {
    assert_eq!(FileName::new("  study  ").unwrap().as_str(), "study");
    assert_eq!(
        FileName::new("Réti Opening").unwrap().as_str(),
        "Réti Opening"
    );
    assert_eq!(FileName::new("a.b-c_1").unwrap().as_str(), "a.b-c_1");
    assert_eq!(FileName::new(""), Err(BrowseError::EmptyName));
    assert_eq!(FileName::new("   "), Err(BrowseError::EmptyName));
}

#[test]
fn file_names_reject_dots_and_separators() {
    assert_eq!(FileName::new("."), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new(".."), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a/b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a\\b"), Err(BrowseError::InvalidName));
}

#[test]
fn file_names_reject_invalid_punctuation() {
    assert_eq!(FileName::new("a:b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a*b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a?b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a\"b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a<b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a>b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a|b"), Err(BrowseError::InvalidName));
}

#[test]
fn file_names_reject_control_characters_and_trailing_dots() {
    assert_eq!(FileName::new("a\0b"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("a\nb"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::new("study."), Err(BrowseError::InvalidName));
}

#[test]
fn file_names_reject_windows_reserved_device_names() {
    for reserved in [
        "CON", "con", "Prn", "AUX", "NUL", "COM1", "com9", "LPT1", "lpt9", "CON.txt", "nul.pgn",
    ] {
        assert_eq!(
            FileName::new(reserved),
            Err(BrowseError::InvalidName),
            "{reserved}"
        );
    }
    for allowed in ["COM0", "COM10", "LPT10", "CONSOLE", "nul_file"] {
        assert_eq!(FileName::new(allowed).unwrap().as_str(), allowed);
    }
}

#[test]
fn pgn_file_names_strip_only_a_pgn_suffix() {
    assert_eq!(FileName::file(" study.pgn ").unwrap().as_str(), "study");
    assert_eq!(FileName::file("study.PGN").unwrap().as_str(), "study");
    assert_eq!(FileName::file("study.Pgn").unwrap().as_str(), "study");
    assert_eq!(FileName::file("study").unwrap().as_str(), "study");
    assert_eq!(FileName::file("my.study.pgn").unwrap().as_str(), "my.study");
    assert_eq!(FileName::file(".pgn"), Err(BrowseError::EmptyName));
    assert_eq!(FileName::file(" .pgn "), Err(BrowseError::EmptyName));
    assert_eq!(FileName::file("CON.pgn"), Err(BrowseError::InvalidName));
    assert_eq!(FileName::file("a.pgnx").unwrap().as_str(), "a.pgnx");
}

#[test]
fn entry_path_accepts_relative_paths_and_reports_names() {
    assert!(EntryPath::root().is_root());
    assert_eq!(EntryPath::root().name(), None);
    let nested = path("openings/study.pgn");
    assert_eq!(nested.name(), Some("study.pgn"));
    assert!(!nested.is_root());
    assert!(nested.starts_with(&path("openings")));
    assert!(nested.starts_with(&EntryPath::root()));
    assert!(!nested.starts_with(&path("other")));
    assert_eq!(
        EntryPath::root().join_name("  study  ").unwrap().as_path(),
        std::path::Path::new("study")
    );
}

#[test]
fn entry_path_rejects_escapes_and_absolute_names() {
    assert!(EntryPath::from_path(PathBuf::from("")).unwrap().is_root());
    assert_eq!(
        EntryPath::from_path(PathBuf::from("a/b"))
            .unwrap()
            .as_path(),
        std::path::Path::new("a/b")
    );
    assert_eq!(
        EntryPath::from_path(PathBuf::from("../escape")),
        Err(BrowseError::InvalidName)
    );
    assert_eq!(
        EntryPath::from_path(PathBuf::from("a/../b")),
        Err(BrowseError::InvalidName)
    );
    assert_eq!(
        EntryPath::from_path(PathBuf::from("/absolute")),
        Err(BrowseError::InvalidName)
    );
    assert_eq!(
        EntryPath::root().join_name(".."),
        Err(BrowseError::InvalidName)
    );
}

#[cfg(unix)]
#[test]
fn entry_path_rejects_non_utf8_components() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let invalid = PathBuf::from(OsString::from_vec(vec![b'a', 0xff]));
    assert_eq!(EntryPath::from_path(invalid), Err(BrowseError::InvalidName));
}

#[test]
fn requests_validate_names_and_default_contents_once() {
    let name = FileName::file("  study.pgn ").unwrap();
    let request = NewFile::new(EntryPath::root(), name, FileKind::Repertoire, None).unwrap();
    assert_eq!(request.parent(), &EntryPath::root());
    assert_eq!(request.name().as_str(), "study");
    assert_eq!(request.kind(), FileKind::Repertoire);
    assert!(request.contents().ends_with('\n'));
    assert!(request.contents().contains("[Result \"*\"]"));
    let exact = NewFile::new(
        EntryPath::root(),
        FileName::file("game").unwrap(),
        FileKind::Game,
        Some(" 1. e4 * "),
    )
    .unwrap();
    assert_eq!(exact.contents(), " 1. e4 * ");
    assert_eq!(
        NewFile::new(
            EntryPath::root(),
            FileName::file("game").unwrap(),
            FileKind::Folder,
            None
        ),
        Err(BrowseError::InvalidKind)
    );
}

#[test]
fn folder_rename_and_move_requests_expose_validated_values() {
    let name = FileName::new("openings").unwrap();
    let folder = NewFolder::new(path("parent"), name.clone());
    assert_eq!(folder.parent(), &path("parent"));
    assert_eq!(folder.name(), &name);
    let rename = RenameEntry::new(path("a.pgn"), FileName::file("b").unwrap());
    assert_eq!(rename.path(), &path("a.pgn"));
    assert_eq!(rename.new_name().as_str(), "b");
    let moved = MoveEntry::new(path("a.pgn"), path("folder"));
    assert_eq!(moved.path(), &path("a.pgn"));
    assert_eq!(moved.target_folder(), &path("folder"));
}

#[test]
fn destination_conflicts_depend_on_existence_and_identity() {
    assert!(!destination_conflicts(false, false));
    assert!(!destination_conflicts(false, true));
    assert!(destination_conflicts(true, false));
    assert!(!destination_conflicts(true, true));
}

#[test]
fn file_entry_finds_itself_and_nested_children() {
    let entries = sample_entries();
    let root = &entries[1];
    assert_eq!(
        root.find(&path("openings/nested/puzzle.pgn"))
            .map(|entry| entry.name.as_str()),
        Some("puzzle")
    );
    assert!(root.find(&path("missing")).is_none());
}

#[test]
fn browser_sorts_once_and_keeps_expansion_and_selection() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    let names: Vec<&str> = browser
        .entries()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["empty", "openings", "alpha", "zeta"]);
    let openings = path("openings");
    browser.toggle_folder(&openings);
    let study = path("openings/rep.pgn");
    browser.select(&study);
    browser.set_entries(sample_entries());
    assert!(browser.is_expanded(&openings));
    assert_eq!(browser.selected(), Some(&study));
}

#[test]
fn browser_clears_missing_selection_but_keeps_expansion() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    let openings = path("openings");
    browser.set_expanded(&openings, true);
    browser.select(&path("openings/rep.pgn"));
    browser.set_entries(vec![file_at("other.pgn", "other", FileKind::Game)]);
    assert!(browser.is_expanded(&openings));
    assert_eq!(browser.selected(), None);
}

#[test]
fn browser_selection_ignores_missing_entries() {
    let mut browser = FileBrowser::new();
    browser.select(&path("openings"));
    assert_eq!(browser.selected(), None);
    browser.set_entries(sample_entries());
    browser.select(&path("openings"));
    assert_eq!(browser.selected(), Some(&path("openings")));
    browser.select(&path("missing"));
    assert_eq!(browser.selected(), None);
    browser.select(&path("alpha.pgn"));
    browser.clear_selection();
    assert_eq!(browser.selected(), None);
}

#[test]
fn browser_expansion_ignores_missing_and_file_paths() {
    let mut browser = FileBrowser::new();
    browser.set_expanded(&path("openings"), true);
    assert!(!browser.is_expanded(&path("openings")));
    browser.set_entries(sample_entries());
    browser.set_expanded(&path("alpha.pgn"), true);
    assert!(!browser.is_expanded(&path("alpha.pgn")));
    browser.set_expanded(&path("openings"), true);
    assert!(browser.is_expanded(&path("openings")));
    browser.set_expanded(&path("openings"), false);
    assert!(!browser.is_expanded(&path("openings")));
    browser.toggle_folder(&path("openings"));
    assert!(browser.is_expanded(&path("openings")));
    browser.toggle_folder(&path("openings"));
    assert!(!browser.is_expanded(&path("openings")));
}

#[test]
fn visible_rows_borrow_entries_and_flatten_expanded_folders() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    let rows = browser.visible_rows();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].depth, 0);
    assert!(std::ptr::eq(rows[0].entry, &browser.entries()[0]));
    browser.set_expanded(&path("openings"), true);
    let rows = browser.visible_rows();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[2].entry.name, "nested");
    assert_eq!(rows[2].depth, 1);
    assert_eq!(rows[3].entry.name, "rep");
}

#[test]
fn visible_rows_filter_and_auto_expand_folders() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    browser.set_search("  PUZZLE ");
    let rows = browser.visible_rows();
    assert_eq!(
        rows.iter()
            .map(|row| (row.depth, row.entry.name.as_str()))
            .collect::<Vec<_>>(),
        [(0, "openings"), (1, "nested"), (2, "puzzle")]
    );
    browser.set_search("");
    browser.set_filter(Some(FileKind::Folder));
    let rows = browser.visible_rows();
    assert_eq!(rows.len(), 3);
    browser.set_filter(Some(FileKind::Repertoire));
    assert_eq!(browser.visible_rows().len(), 2);
    browser.set_filter(Some(FileKind::Tournament));
    assert!(browser.visible_rows().is_empty());
    browser.set_filter(None);
    assert_eq!(browser.visible_rows().len(), 4);
}

#[test]
fn visible_rows_keep_folder_matching_name_filter() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    browser.set_filter(Some(FileKind::Folder));
    browser.set_search("nested");
    let rows = browser.visible_rows();
    assert_eq!(
        rows.iter()
            .map(|row| (row.depth, row.entry.name.as_str()))
            .collect::<Vec<_>>(),
        [(0, "openings"), (1, "nested")]
    );
}

#[test]
fn visible_files_are_counted_from_top_to_bottom() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    assert_eq!(browser.next_uncounted(), Some(&path("alpha.pgn")));
    browser.set_expanded(&path("openings"), true);
    assert_eq!(browser.next_uncounted(), Some(&path("openings/rep.pgn")));
    browser.set_game_count(&path("openings/rep.pgn"), Some(2));
    browser.set_game_count(&path("missing.pgn"), Some(9));
    browser.set_game_count(&path("alpha.pgn"), None);
    let entry = |name: &str| browser.entry(&path(name)).unwrap();
    assert_eq!(entry("openings/rep.pgn").game_count, Some(2));
    assert_eq!(entry("openings/rep.pgn").status, EntryStatus::Readable);
    // A file that cannot be read is not tried again and again.
    assert_eq!(entry("alpha.pgn").status, EntryStatus::Unreadable);
    assert_eq!(browser.next_uncounted(), Some(&path("zeta.pgn")));
    browser.set_game_count(&path("zeta.pgn"), Some(4));
    assert_eq!(browser.next_uncounted(), None);
}

#[test]
fn replace_path_remaps_nested_expansion_and_selection() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    browser.set_expanded(&path("openings"), true);
    browser.set_expanded(&path("openings/nested"), true);
    browser.set_expanded(&path("empty"), true);
    browser.select(&path("openings/nested/puzzle.pgn"));
    browser.replace_path(&path("openings"), &path("archive/openings"));
    assert!(browser.is_expanded(&path("archive/openings")));
    assert!(browser.is_expanded(&path("archive/openings/nested")));
    assert!(browser.is_expanded(&path("empty")));
    assert!(!browser.is_expanded(&path("openings")));
    assert_eq!(
        browser.selected(),
        Some(&path("archive/openings/nested/puzzle.pgn"))
    );
    browser.replace_path(&path("openings"), &path("archive/openings"));
}

#[test]
fn search_and_filter_getters_report_current_values() {
    let mut browser = FileBrowser::new();
    assert_eq!(browser.search(), "");
    assert_eq!(browser.filter(), None);
    browser.set_search("puzzle");
    assert_eq!(browser.search(), "puzzle");
    browser.set_filter(Some(FileKind::Puzzle));
    assert_eq!(browser.filter(), Some(FileKind::Puzzle));
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the performance test measures filter latency directly"
)]
fn filtering_ten_thousand_files_stays_fast() {
    let mut entries = Vec::new();
    for index in 0..10_000 {
        entries.push(file_at(
            &format!("game_{index}.pgn"),
            &format!("game_{index}"),
            FileKind::Game,
        ));
    }
    let mut browser = FileBrowser::new();
    browser.set_entries(entries);
    // The fastest of several runs measures the filter, not other programs.
    let elapsed = (0..20)
        .map(|_| {
            let start = std::time::Instant::now();
            browser.set_search("9999");
            let rows = browser.visible_rows().len();
            let elapsed = start.elapsed();
            assert_eq!(rows, 1);
            elapsed
        })
        .min()
        .unwrap();
    assert!(
        elapsed < std::time::Duration::from_millis(2),
        "filtering took {elapsed:?}"
    );
}

#[test]
fn errors_have_user_readable_messages() {
    assert_eq!(BrowseError::EmptyName.to_string(), "a name is required");
    assert!(
        BrowseError::Partial { kept: vec![] }
            .to_string()
            .contains("partway")
    );
    assert!(BrowseError::TrashFailed.to_string().contains("trash"));
    assert!(
        BrowseError::PermissionDenied
            .to_string()
            .contains("permission")
    );
    assert!(BrowseError::NoSpace.to_string().contains("space"));
    assert!(
        BrowseError::Io(std::io::ErrorKind::Other)
            .to_string()
            .contains("failed")
    );
}

#[test]
fn replace_path_same_path_is_noop_and_works_without_selection() {
    let mut browser = FileBrowser::new();
    browser.set_entries(sample_entries());
    browser.set_expanded(&path("openings"), true);
    browser.replace_path(&path("openings"), &path("openings"));
    assert!(browser.is_expanded(&path("openings")));
    browser.replace_path(&path("openings"), &path("archive"));
    assert!(browser.is_expanded(&path("archive")));
    assert_eq!(browser.selected(), None);
}

#[test]
fn unicode_text_search_matches_case_insensitively() {
    let mut browser = FileBrowser::new();
    browser.set_entries(vec![file_at("reti.pgn", "Réti Opening", FileKind::Game)]);
    browser.set_search("RÉTI");
    let rows = browser.visible_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].entry.name, "Réti Opening");
}

#[test]
fn sorting_breaks_case_folded_ties_with_exact_names() {
    let mut browser = FileBrowser::new();
    browser.set_entries(vec![
        file_at("lower.pgn", "case", FileKind::Game),
        file_at("upper.pgn", "Case", FileKind::Game),
    ]);
    let names: Vec<&str> = browser
        .entries()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["Case", "case"]);
}

#[derive(Default)]
struct RecordingShelf {
    calls: std::sync::Mutex<Vec<String>>,
    error: std::sync::Mutex<Option<BrowseError>>,
}

impl RecordingShelf {
    fn record(&self, call: String) -> Result<(), BrowseError> {
        self.calls.lock().expect("calls").push(call);
        match self.error.lock().expect("error").clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("calls").clone()
    }
}

impl FileShelf for RecordingShelf {
    fn list(&self) -> Result<Vec<FileEntry>, BrowseError> {
        self.record("list".to_owned())?;
        Ok(vec![file_at("a.pgn", "a", FileKind::Game)])
    }

    fn count_games(&self, _path: &EntryPath, _count: GameCounter) -> Result<u64, BrowseError> {
        self.record("count".to_owned())?;
        Ok(1)
    }

    fn create_file(&self, request: &NewFile) -> Result<EntryPath, BrowseError> {
        self.record(format!(
            "file:{}:{}:{}",
            request.parent().as_path().display(),
            request.name().as_str(),
            request.kind().as_str()
        ))?;
        EntryPath::from_path(PathBuf::from(format!("{}.pgn", request.name().as_str())))
    }

    fn create_folder(&self, request: &NewFolder) -> Result<EntryPath, BrowseError> {
        self.record(format!(
            "folder:{}:{}",
            request.parent().as_path().display(),
            request.name().as_str()
        ))?;
        EntryPath::from_path(PathBuf::from(request.name().as_str()))
    }

    fn rename(&self, request: &RenameEntry) -> Result<EntryPath, BrowseError> {
        self.record(format!(
            "rename:{}:{}",
            request.path().as_path().display(),
            request.new_name().as_str()
        ))?;
        EntryPath::from_path(PathBuf::from(format!(
            "{}.pgn",
            request.new_name().as_str()
        )))
    }

    fn move_entry(&self, request: &MoveEntry) -> Result<EntryPath, BrowseError> {
        self.record("move".to_owned())?;
        Ok(request.path().clone())
    }

    fn duplicate(&self, path: &EntryPath) -> Result<EntryPath, BrowseError> {
        self.record("duplicate".to_owned())?;
        Ok(path.clone())
    }

    fn delete(&self, path: &EntryPath) -> Result<(), BrowseError> {
        self.record(format!("delete:{}", path.as_path().display()))
    }

    fn set_kind(&self, _path: &EntryPath, _kind: FileKind) -> Result<(), BrowseError> {
        self.record("kind".to_owned())
    }
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "one test checks every validation branch and recorded shelf call"
)]
fn list_create_rename_and_remove_validate_before_calling_the_shelf() {
    let shelf = RecordingShelf::default();
    let listed = list_entries(&shelf).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(
        create_file(&shelf, EntryPath::root(), " study.pgn ", FileKind::Puzzle).expect("create"),
        path("study.pgn")
    );
    assert_eq!(
        create_file(&shelf, EntryPath::root(), "", FileKind::Game),
        Err(BrowseError::EmptyName)
    );
    assert_eq!(
        create_file(&shelf, EntryPath::root(), "study", FileKind::Folder),
        Err(BrowseError::InvalidKind)
    );
    assert_eq!(
        create_folder(&shelf, path("openings"), " nested ").expect("folder"),
        path("nested")
    );
    assert_eq!(
        create_folder(&shelf, EntryPath::root(), "bad/name"),
        Err(BrowseError::InvalidName)
    );
    assert_eq!(
        rename_entry(&shelf, path("study.pgn"), " renamed ", false).expect("rename"),
        path("renamed.pgn")
    );
    assert_eq!(
        rename_entry(&shelf, path("openings"), "archive", true).expect("rename folder"),
        path("archive.pgn")
    );
    assert_eq!(
        rename_entry(&shelf, path("a.pgn"), "", false),
        Err(BrowseError::EmptyName)
    );
    remove_entry(&shelf, &path("study.pgn")).expect("remove");
    assert_eq!(
        shelf.calls(),
        vec![
            "list".to_owned(),
            "file::study:puzzle".to_owned(),
            "folder:openings:nested".to_owned(),
            "rename:study.pgn:renamed".to_owned(),
            "rename:openings:archive".to_owned(),
            "delete:study.pgn".to_owned(),
        ]
    );
    *shelf.error.lock().expect("error") = Some(BrowseError::NotFound);
    assert_eq!(list_entries(&shelf), Err(BrowseError::NotFound));
    assert_eq!(
        remove_entry(&shelf, &path("gone.pgn")),
        Err(BrowseError::NotFound)
    );
}

#[test]
fn modified_times_format_utc_dates_and_reject_times_before_the_epoch() {
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400);
    let modified = ModifiedTime::from_system_time(time).expect("valid date");
    assert_eq!(
        (modified.year(), modified.month(), modified.day()),
        (1970, 1, 2)
    );
    let before = std::time::UNIX_EPOCH - std::time::Duration::from_secs(1);
    assert_eq!(ModifiedTime::from_system_time(before), None);
}

#[derive(Default)]
struct StateStubShelf;

impl FileShelf for StateStubShelf {
    fn list(&self) -> Result<Vec<FileEntry>, BrowseError> {
        Ok(Vec::new())
    }

    fn count_games(&self, _p: &EntryPath, _c: GameCounter) -> Result<u64, BrowseError> {
        Ok(0)
    }

    fn create_file(&self, _r: &NewFile) -> Result<EntryPath, BrowseError> {
        Ok(EntryPath::root())
    }

    fn create_folder(&self, _r: &NewFolder) -> Result<EntryPath, BrowseError> {
        Ok(EntryPath::root())
    }

    fn rename(&self, _r: &RenameEntry) -> Result<EntryPath, BrowseError> {
        Ok(EntryPath::root())
    }

    fn move_entry(&self, _r: &MoveEntry) -> Result<EntryPath, BrowseError> {
        Ok(EntryPath::root())
    }

    fn duplicate(&self, p: &EntryPath) -> Result<EntryPath, BrowseError> {
        Ok(p.clone())
    }

    fn delete(&self, _p: &EntryPath) -> Result<(), BrowseError> {
        Ok(())
    }

    fn set_kind(&self, _p: &EntryPath, _k: FileKind) -> Result<(), BrowseError> {
        Ok(())
    }
}

fn state_shelf() -> Arc<dyn FileShelf> {
    Arc::new(StateStubShelf)
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "one test checks listing and folder jobs becoming stale together"
)]
fn newer_listing_and_folder_choice_drop_late_results() {
    let mut files = FilesSession::new(
        state_shelf(),
        PathBuf::from("/remembered"),
        PathBuf::from("/default"),
    );
    assert_eq!(files.root(), Path::new("/remembered"));
    assert_eq!(files.default_root(), Path::new("/default"));
    let first = files.begin_list();
    let second = files.begin_list();
    assert!(files.finish_list::<()>(first, Ok(Ok(Vec::new()))).is_none());
    assert!(
        files
            .finish_list::<()>(second, Ok(Ok(Vec::new())))
            .is_some()
    );
    let old = files.begin_folder();
    let new = files.begin_folder();
    assert!(!files.cancel_folder(old));
    assert!(!files.is_current_folder(old));
    assert!(files.is_current_folder(new));
    let switched = files
        .finish_folder::<()>(new, Ok(Ok((PathBuf::from("/new"), state_shelf()))))
        .expect("current")
        .expect("ok")
        .expect("path");
    assert_eq!(switched, PathBuf::from("/new"));
    assert_eq!(files.root(), Path::new("/new"));
    assert!(!files.is_current_folder(new));
    assert!(
        files
            .finish_folder::<()>(new, Ok(Ok((PathBuf::from("/late"), state_shelf()))))
            .is_none()
    );
    assert_eq!(files.root(), Path::new("/new"));
}

#[test]
fn current_folder_errors_and_cancels_are_reported_once() {
    let mut files = FilesSession::new(
        state_shelf(),
        PathBuf::from("/old"),
        PathBuf::from("/default"),
    );
    let job = files.begin_folder();
    let error = files
        .finish_folder::<()>(job, Ok(Err(BrowseError::PermissionDenied)))
        .expect("current")
        .expect("outer ok")
        .expect_err("inner error");
    assert_eq!(error, BrowseError::PermissionDenied);
    assert_eq!(files.root(), Path::new("/old"));
    let job = files.begin_folder();
    assert!(files.cancel_folder(job));
    assert!(!files.cancel_folder(job));
}

#[test]
fn chosen_root_round_trips_and_invalid_values_fall_back() {
    let store = crate::remember_choice::MemoryStore::new();
    let (root, replaced) = load_root(&store);
    assert_eq!(root, None);
    assert!(!replaced);
    save_root(&store, Path::new("/games/chosen")).unwrap();
    let (root, replaced) = load_root(&store);
    assert_eq!(root, Some(PathBuf::from("/games/chosen")));
    assert!(!replaced);
    assert!(matches!(
        save_root(&store, Path::new("")),
        Err(crate::remember_choice::StoreError::Invalid)
    ));
    store.write(ROOT_KEY, r#""""#).unwrap();
    let (root, replaced) = load_root(&store);
    assert_eq!(root, None);
    assert!(replaced);
}
#[test]
fn file_changes_wait_for_running_saves_below_the_changed_path() {
    let mut files = FilesSession::new(
        state_shelf(),
        PathBuf::from("/games"),
        PathBuf::from("/games"),
    );
    files.begin_save(Path::new("/games/books/a.pgn"));
    let rename = FileChange::Rename {
        root: PathBuf::from("/games"),
        path: EntryPath::from_path(PathBuf::from("books")).expect("path"),
        name: "library".to_owned(),
        folder: true,
    };
    files.queue_change(rename.clone());
    assert!(files.start_change().is_none());
    assert!(files.save_blocked(Path::new("/games/books/a.pgn")));
    assert!(!files.save_blocked(Path::new("/games/other.pgn")));
    files.finish_save_path(Path::new("/games/books/a.pgn"));
    assert_eq!(files.start_change(), Some(rename.clone()));
    assert!(files.save_blocked(Path::new("/games/books/a.pgn")));
    files.finish_change();
    assert!(files.changes_settled());
    assert!(!files.save_blocked(Path::new("/games/books/a.pgn")));

    files.begin_save(Path::new("/games/elsewhere/a.pgn"));
    files.queue_change(rename.clone());
    assert_eq!(files.start_change(), Some(rename));
    files.finish_change();
    files.finish_save_path(Path::new("/games/elsewhere/a.pgn"));
}

#[test]
fn saves_wait_for_queued_and_running_file_or_folder_changes_only_below_the_source() {
    let mut files = FilesSession::new(
        state_shelf(),
        PathBuf::from("/games"),
        PathBuf::from("/games"),
    );
    let rename = FileChange::Rename {
        root: PathBuf::from("/games"),
        path: EntryPath::from_path(PathBuf::from("books/a.pgn")).expect("path"),
        name: "b".to_owned(),
        folder: false,
    };
    files.queue_change(rename.clone());
    assert!(files.save_blocked(Path::new("/games/books/a.pgn")));
    assert!(!files.save_blocked(Path::new("/games/books/other.pgn")));
    assert_eq!(files.start_change(), Some(rename));
    assert!(files.save_blocked(Path::new("/games/books/a.pgn")));
    files.finish_change();
    files.queue_change(FileChange::Remove {
        root: PathBuf::from("/games"),
        path: EntryPath::from_path(PathBuf::from("books")).expect("path"),
    });
    assert!(files.save_blocked(Path::new("/games/books/sidecar/a.pgn")));
    assert!(!files.save_blocked(Path::new("/games/books2/a.pgn")));
}

#[test]
fn file_changes_run_one_at_a_time_in_request_order() {
    let mut files = FilesSession::new(
        state_shelf(),
        PathBuf::from("/games"),
        PathBuf::from("/games"),
    );
    let rename = FileChange::Rename {
        root: PathBuf::from("/games"),
        path: EntryPath::from_path(PathBuf::from("a.pgn")).expect("path"),
        name: "b".to_owned(),
        folder: false,
    };
    let remove = FileChange::Remove {
        root: PathBuf::from("/games"),
        path: EntryPath::from_path(PathBuf::from("c.pgn")).expect("path"),
    };
    assert_eq!(rename.root(), Path::new("/games"));
    assert_eq!(remove.path().as_path(), Path::new("c.pgn"));
    assert!(!files.change_running());
    assert!(files.next_change().is_none());
    files.queue_change(rename.clone());
    files.queue_change(remove.clone());
    assert_eq!(files.next_change(), Some(&rename));
    assert_eq!(files.start_change(), Some(rename));
    assert!(files.start_change().is_none());
    files.finish_change();
    assert_eq!(files.start_change(), Some(remove));
    files.finish_change();
    assert!(files.start_change().is_none());
}
#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "one test verifies failed, retried and waiting root saves together"
)]
fn root_save_retries_only_a_newer_failed_value() {
    let mut files = FilesSession::new(
        state_shelf(),
        PathBuf::from("/old"),
        PathBuf::from("/default"),
    );
    let first = files.request_root_save().expect("first");
    assert_eq!(first.value(), &PathBuf::from("/old"));
    let job = files.begin_folder();
    files
        .finish_folder::<()>(job, Ok(Ok((PathBuf::from("/new"), state_shelf()))))
        .expect("current")
        .expect("ok")
        .expect("root");
    assert!(files.request_root_save().is_none());
    let next = files.save_finished(false);
    assert!(matches!(next, Next::Write(write) if write.value() == &PathBuf::from("/new")));
    assert!(matches!(files.save_finished(false), Next::Failed(root) if root == Path::new("/new")));
    let again = files.retry_save().expect("kept failed value retried again");
    assert_eq!(again.value(), &PathBuf::from("/new"));
    assert!(matches!(files.save_finished(true), Next::Done));
    assert!(files.save_settled());
    files.request_root_save().expect("first again");
    let job = files.begin_folder();
    files
        .finish_folder::<()>(job, Ok(Ok((PathBuf::from("/third"), state_shelf()))))
        .expect("current")
        .expect("ok")
        .expect("root");
    assert!(files.request_root_save().is_none());
    let next = files.save_finished(false);
    assert!(matches!(next, Next::Write(write) if write.value() == &PathBuf::from("/third")));
    assert!(
        matches!(files.save_finished(false), Next::Failed(root) if root == Path::new("/third"))
    );
    let retry = files.retry_save().expect("kept third root");
    assert_eq!(retry.value(), &PathBuf::from("/third"));
    assert!(matches!(files.save_finished(true), Next::Done));
}
