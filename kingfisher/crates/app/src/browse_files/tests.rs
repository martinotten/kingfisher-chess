use std::path::PathBuf;
use std::sync::Mutex;

use super::*;

#[derive(Default)]
struct RecordingShelf {
    entries: Vec<FileEntry>,
    calls: Mutex<Vec<String>>,
    list_error: Option<BrowseError>,
    result: Option<EntryPath>,
}

impl RecordingShelf {
    fn with_entries(entries: Vec<FileEntry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    fn record(&self, name: &str) -> Result<EntryPath, BrowseError> {
        self.calls.lock().unwrap().push(name.to_owned());
        Ok(self.result.clone().unwrap_or_else(EntryPath::root))
    }

    fn recorded(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl FileShelf for RecordingShelf {
    fn list(&self, _: fn(&str) -> usize) -> Result<Vec<FileEntry>, BrowseError> {
        if let Some(error) = &self.list_error {
            return Err(error.clone());
        }
        Ok(self.entries.clone())
    }

    fn create_file(&self, _: &NewFile) -> Result<EntryPath, BrowseError> {
        self.record("create_file")
    }

    fn create_folder(&self, _: &NewFolder) -> Result<EntryPath, BrowseError> {
        self.record("create_folder")
    }

    fn rename(&self, _: &RenameEntry) -> Result<EntryPath, BrowseError> {
        self.record("rename")
    }

    fn move_entry(&self, _: &MoveEntry) -> Result<EntryPath, BrowseError> {
        self.record("move_entry")
    }

    fn duplicate(&self, _: &EntryPath) -> Result<EntryPath, BrowseError> {
        self.record("duplicate")
    }

    fn delete(&self, _: &EntryPath) -> Result<(), BrowseError> {
        self.calls.lock().unwrap().push("delete".to_owned());
        Ok(())
    }

    fn set_kind(&self, _: &EntryPath, _: FileKind) -> Result<(), BrowseError> {
        self.calls.lock().unwrap().push("set_kind".to_owned());
        Ok(())
    }
}

fn count_lines(text: &str) -> usize {
    text.lines().count()
}

fn path(value: &str) -> EntryPath {
    EntryPath::from_path(PathBuf::from(value)).unwrap()
}

fn file(name: &str, kind: FileKind) -> FileEntry {
    file_at(&format!("{name}.pgn"), name, kind)
}

fn file_at(location: &str, name: &str, kind: FileKind) -> FileEntry {
    FileEntry {
        path: path(location),
        name: name.to_owned(),
        kind,
        tags: Vec::new(),
        game_count: 1,
        children: Vec::new(),
    }
}

fn folder_at(location: &str, name: &str, children: Vec<FileEntry>) -> FileEntry {
    FileEntry {
        path: path(location),
        name: name.to_owned(),
        kind: FileKind::Folder,
        tags: Vec::new(),
        game_count: 0,
        children,
    }
}

fn folder(name: &str, children: Vec<FileEntry>) -> FileEntry {
    folder_at(name, name, children)
}

fn sample_entries() -> Vec<FileEntry> {
    vec![
        file("zeta", FileKind::Game),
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
        file("alpha", FileKind::Other),
        folder("empty", Vec::new()),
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
fn file_kind_parses_every_persisted_name() {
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
}

#[test]
fn file_kind_rejects_unknown_names_and_lists_file_kinds() {
    assert_eq!(FileKind::from_name("unknown"), None);
    assert_eq!(FileKind::from_name("GAME"), None);
    assert_eq!(FileKind::FILE_KINDS.len(), 5);
    assert!(!FileKind::FILE_KINDS.contains(&FileKind::Folder));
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
}

#[test]
fn entry_path_rejects_escapes_and_absolute_names() {
    assert!(EntryPath::root().starts_with(&EntryPath::root()));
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
}

#[test]
fn entry_path_join_validates_trimmed_names() {
    let joined = EntryPath::root().join_name("  study  ").unwrap();
    assert_eq!(joined.as_path(), std::path::Path::new("study"));
    assert_eq!(
        EntryPath::root().join_name(".."),
        Err(BrowseError::InvalidName)
    );
    assert_eq!(
        EntryPath::root().join_name("  "),
        Err(BrowseError::EmptyName)
    );
}

#[test]
fn file_entry_finds_itself_and_nested_children() {
    let entries = sample_entries();
    let root = &entries[1];
    assert_eq!(
        root.find(&path("openings")).map(|e| e.name.as_str()),
        Some("openings")
    );
    assert_eq!(
        root.find(&path("openings/nested/puzzle.pgn"))
            .map(|e| e.name.as_str()),
        Some("puzzle")
    );
    assert!(root.find(&path("missing")).is_none());
}

#[test]
fn names_are_trimmed_and_allow_unicode_and_punctuation() {
    assert_eq!(validate_name("  study  "), Ok("study".to_owned()));
    assert_eq!(validate_name("Réti Opening"), Ok("Réti Opening".to_owned()));
    assert_eq!(validate_name("a.b-c_1"), Ok("a.b-c_1".to_owned()));
    assert_eq!(validate_name(""), Err(BrowseError::EmptyName));
    assert_eq!(validate_name("   "), Err(BrowseError::EmptyName));
}

#[test]
fn names_reject_dots_separators_and_invalid_characters() {
    assert_eq!(validate_name("."), Err(BrowseError::InvalidName));
    assert_eq!(validate_name(".."), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a/b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a\\b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a:b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a*b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a?b"), Err(BrowseError::InvalidName));
}

#[test]
fn names_reject_quotes_angles_pipes_and_control_characters() {
    assert_eq!(validate_name("a\"b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a<b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a>b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a|b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a\0b"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("a\nb"), Err(BrowseError::InvalidName));
    assert_eq!(validate_name("study."), Err(BrowseError::InvalidName));
}

#[test]
fn names_reject_windows_reserved_device_names() {
    for reserved in [
        "CON", "con", "Prn", "AUX", "NUL", "COM1", "com9", "LPT1", "lpt9", "CON.txt", "nul.pgn",
    ] {
        assert_eq!(
            validate_name(reserved),
            Err(BrowseError::InvalidName),
            "{reserved}"
        );
    }
}

#[test]
fn similar_names_are_not_reserved() {
    for allowed in ["COM0", "COM10", "LPT10", "CONSOLE", "nul_file"] {
        assert_eq!(validate_name(allowed), Ok(allowed.to_owned()));
    }
}

#[test]
fn file_stem_strips_only_a_pgn_suffix() {
    assert_eq!(file_stem(" study.pgn "), Ok("study".to_owned()));
    assert_eq!(file_stem("study.PGN"), Ok("study".to_owned()));
    assert_eq!(file_stem("study.Pgn"), Ok("study".to_owned()));
    assert_eq!(file_stem("study"), Ok("study".to_owned()));
    assert_eq!(file_stem("my.study.pgn"), Ok("my.study".to_owned()));
    assert_eq!(file_stem("x"), Ok("x".to_owned()));
    assert_eq!(file_stem("a.pgnx"), Ok("a.pgnx".to_owned()));
}

#[test]
fn file_stem_rejects_empty_and_reserved_names() {
    assert_eq!(file_stem(".pgn"), Err(BrowseError::EmptyName));
    assert_eq!(file_stem(" .pgn "), Err(BrowseError::EmptyName));
    assert_eq!(file_stem("CON.pgn"), Err(BrowseError::InvalidName));
}

#[test]
fn file_kind_and_contents_validation_defaults() {
    for kind in FileKind::FILE_KINDS {
        assert_eq!(validate_file_kind(kind), Ok(()));
    }
    assert_eq!(
        validate_file_kind(FileKind::Folder),
        Err(BrowseError::InvalidKind)
    );
    assert!(normalize_contents(None).starts_with("[Event \"?\"]"));
    assert!(normalize_contents(Some("  ")).starts_with("[Event \"?\"]"));
    assert_eq!(normalize_contents(Some("  1. e4 *  ")), "1. e4 *");
    assert_eq!(normalize_contents(Some("1. e4 *")), "1. e4 *");
    assert!(normalize_contents(None).contains("[Result \"*\"]"));
}

#[test]
fn sorting_puts_folders_first_then_case_insensitive_names() {
    let mut entries = vec![
        file("beta", FileKind::Game),
        file("Beta", FileKind::Game),
        folder("zeta", Vec::new()),
        file("alpha", FileKind::Game),
        folder("Alpha", Vec::new()),
    ];
    sort_entries(&mut entries);
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "zeta", "alpha", "Beta", "beta"]);
    let mut nested = sample_entries();
    sort_entries(&mut nested);
    let names: Vec<&str> = nested.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["empty", "openings", "alpha", "zeta"]);
    let children: Vec<&str> = nested[1]
        .children
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(children, ["nested", "rep"]);
}

#[test]
fn filtering_searches_names_and_prunes_empty_folders() {
    let entries = sample_entries();
    let names = |list: &[FileEntry]| -> Vec<String> {
        let mut result = Vec::new();
        fn collect(entries: &[FileEntry], result: &mut Vec<String>) {
            for entry in entries {
                result.push(entry.name.clone());
                collect(&entry.children, result);
            }
        }
        collect(list, &mut result);
        result
    };
    assert_eq!(
        names(&filter_entries(&entries, "", None)),
        [
            "empty", "openings", "nested", "puzzle", "rep", "alpha", "zeta"
        ]
    );
    assert_eq!(
        names(&filter_entries(&entries, "  PUZZLE ", None)),
        ["openings", "nested", "puzzle"]
    );
    assert_eq!(
        names(&filter_entries(&entries, "", Some(FileKind::Repertoire))),
        ["openings", "rep"]
    );
    assert_eq!(
        names(&filter_entries(&entries, "", Some(FileKind::Folder))),
        ["empty", "openings", "nested"]
    );
    assert_eq!(
        names(&filter_entries(&entries, "nested", Some(FileKind::Folder))),
        ["openings", "nested"]
    );
    let missing = filter_entries(&entries, "nothing", None);
    assert!(missing.is_empty());
    let other = filter_entries(&entries, "alpha", Some(FileKind::Game));
    assert!(other.is_empty());
}

#[test]
fn browser_reload_keeps_expanded_folders_and_surviving_selection() {
    let shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    browser.reload(&shelf, count_lines).unwrap();
    let names: Vec<&str> = browser
        .entries()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["empty", "openings", "alpha", "zeta"]);
    let openings = path("openings");
    browser.toggle_folder(&openings);
    assert!(browser.is_expanded(&openings));
    let study = path("openings/rep.pgn");
    browser.select(&study);
    browser.reload(&shelf, count_lines).unwrap();
    assert!(browser.is_expanded(&openings));
    assert_eq!(browser.selected(), Some(&study));
}

#[test]
fn browser_reload_clears_missing_selection_but_keeps_expansion() {
    let mut shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    browser.reload(&shelf, count_lines).unwrap();
    let openings = path("openings");
    browser.set_expanded(&openings, true);
    browser.select(&path("openings/rep.pgn"));
    shelf.entries = vec![file("other", FileKind::Game)];
    browser.reload(&shelf, count_lines).unwrap();
    assert!(browser.is_expanded(&openings));
    assert_eq!(browser.selected(), None);
}

#[test]
fn browser_reload_propagates_errors_without_changing_state() {
    let mut shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    browser.reload(&shelf, count_lines).unwrap();
    shelf.list_error = Some(BrowseError::Io);
    assert_eq!(browser.reload(&shelf, count_lines), Err(BrowseError::Io));
    assert!(!browser.entries().is_empty());
}

#[test]
fn browser_selection_ignores_missing_entries() {
    let shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    assert_eq!(browser.search(), "");
    assert_eq!(browser.filter(), None);
    assert_eq!(browser.selected(), None);
    browser.select(&path("openings"));
    assert_eq!(browser.selected(), None);
    browser.reload(&shelf, count_lines).unwrap();
    browser.select(&path("openings"));
    assert_eq!(browser.selected(), Some(&path("openings")));
    browser.select(&path("missing"));
    assert_eq!(browser.selected(), None);
    browser.select(&path("alpha.pgn"));
    browser.clear_selection();
    assert_eq!(browser.selected(), None);
    assert_eq!(
        browser.entry(&path("openings/rep.pgn")).unwrap().name,
        "rep"
    );
    assert!(browser.entry(&path("nothing")).is_none());
}

#[test]
fn browser_expansion_ignores_missing_and_file_paths() {
    let shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    browser.set_expanded(&path("openings"), true);
    assert!(!browser.is_expanded(&path("openings")));
    browser.toggle_folder(&path("openings"));
    assert!(!browser.is_expanded(&path("openings")));
    browser.reload(&shelf, count_lines).unwrap();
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
fn visible_rows_flatten_only_expanded_folders() {
    let shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    browser.reload(&shelf, count_lines).unwrap();
    let rows = browser.visible_rows();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].depth, 0);
    browser.set_expanded(&path("openings"), true);
    let rows = browser.visible_rows();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[2].entry.name, "nested");
    assert_eq!(rows[2].depth, 1);
    assert_eq!(rows[3].entry.name, "rep");
    assert_eq!(rows[3].depth, 1);
}

#[test]
fn visible_rows_expand_all_folders_while_filtering() {
    let shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    browser.reload(&shelf, count_lines).unwrap();
    browser.set_search("puzzle");
    let rows = browser.visible_rows();
    assert_eq!(
        rows.iter()
            .map(|row| (row.depth, row.entry.name.as_str()))
            .collect::<Vec<_>>(),
        [(0, "openings"), (1, "nested"), (2, "puzzle")]
    );
    browser.set_search("");
    browser.set_filter(Some(FileKind::Folder));
    assert_eq!(browser.visible_rows().len(), 3);
    browser.set_filter(None);
    assert_eq!(browser.visible_rows().len(), 4);
}

#[test]
fn create_actions_forward_validated_requests() {
    let expected = path("study.pgn");
    let shelf = RecordingShelf {
        result: Some(expected.clone()),
        ..RecordingShelf::default()
    };
    let create = NewFile {
        parent: EntryPath::root(),
        name: " study ".to_owned(),
        kind: FileKind::Game,
        contents: None,
    };
    assert_eq!(create_file(&shelf, &create), Ok(expected.clone()));
    let folder_request = NewFolder {
        parent: EntryPath::root(),
        name: "openings".to_owned(),
    };
    assert_eq!(create_folder(&shelf, &folder_request), Ok(expected));
    assert_eq!(shelf.recorded(), ["create_file", "create_folder"]);
}

#[test]
fn edit_actions_forward_validated_requests() {
    let expected = path("study.pgn");
    let shelf = RecordingShelf {
        result: Some(expected.clone()),
        ..RecordingShelf::default()
    };
    let rename = RenameEntry {
        path: path("study.pgn"),
        new_name: "renamed".to_owned(),
    };
    assert_eq!(rename_entry(&shelf, &rename), Ok(expected.clone()));
    let move_request = MoveEntry {
        path: path("study.pgn"),
        target_folder: EntryPath::root(),
    };
    assert_eq!(move_entry(&shelf, &move_request), Ok(expected.clone()));
    assert_eq!(duplicate_entry(&shelf, &path("study.pgn")), Ok(expected));
    assert_eq!(delete_entry(&shelf, &path("study.pgn")), Ok(()));
    assert_eq!(
        change_kind(&shelf, &path("study.pgn"), FileKind::Puzzle),
        Ok(())
    );
    assert_eq!(
        shelf.recorded(),
        ["rename", "move_entry", "duplicate", "delete", "set_kind"]
    );
}

#[test]
fn file_and_folder_actions_reject_invalid_requests_before_the_shelf() {
    let shelf = RecordingShelf::default();
    let bad_file = NewFile {
        parent: EntryPath::root(),
        name: "CON".to_owned(),
        kind: FileKind::Game,
        contents: None,
    };
    assert_eq!(
        create_file(&shelf, &bad_file),
        Err(BrowseError::InvalidName)
    );
    let folder_kind = NewFile {
        parent: EntryPath::root(),
        name: "study".to_owned(),
        kind: FileKind::Folder,
        contents: None,
    };
    assert_eq!(
        create_file(&shelf, &folder_kind),
        Err(BrowseError::InvalidKind)
    );
    let empty_file = NewFile {
        parent: EntryPath::root(),
        name: " .pgn ".to_owned(),
        kind: FileKind::Game,
        contents: None,
    };
    assert_eq!(
        create_file(&shelf, &empty_file),
        Err(BrowseError::EmptyName)
    );
    let bad_folder = NewFolder {
        parent: EntryPath::root(),
        name: "../x".to_owned(),
    };
    assert_eq!(
        create_folder(&shelf, &bad_folder),
        Err(BrowseError::InvalidName)
    );
    assert!(shelf.recorded().is_empty());
}

#[test]
fn entry_actions_reject_root_invalid_names_and_moves_into_self() {
    let shelf = RecordingShelf::default();
    let root_rename = RenameEntry {
        path: EntryPath::root(),
        new_name: "x".to_owned(),
    };
    assert_eq!(
        rename_entry(&shelf, &root_rename),
        Err(BrowseError::NotFound)
    );
    let bad_rename = RenameEntry {
        path: path("study.pgn"),
        new_name: "bad/name".to_owned(),
    };
    assert_eq!(
        rename_entry(&shelf, &bad_rename),
        Err(BrowseError::InvalidName)
    );
    let root_move = MoveEntry {
        path: EntryPath::root(),
        target_folder: EntryPath::root(),
    };
    assert_eq!(move_entry(&shelf, &root_move), Err(BrowseError::NotFound));
    let into_itself = MoveEntry {
        path: path("openings"),
        target_folder: path("openings/nested"),
    };
    assert_eq!(
        move_entry(&shelf, &into_itself),
        Err(BrowseError::InvalidMove)
    );
    assert_eq!(
        duplicate_entry(&shelf, &EntryPath::root()),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        delete_entry(&shelf, &EntryPath::root()),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        change_kind(&shelf, &EntryPath::root(), FileKind::Game),
        Err(BrowseError::NotFound)
    );
    assert_eq!(
        change_kind(&shelf, &path("study.pgn"), FileKind::Folder),
        Err(BrowseError::InvalidKind)
    );
    assert!(shelf.recorded().is_empty());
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
fn browser_getters_report_active_search_and_filter() {
    let shelf = RecordingShelf::with_entries(sample_entries());
    let mut browser = FileBrowser::new();
    browser.reload(&shelf, count_lines).unwrap();
    browser.set_search("puzzle");
    assert_eq!(browser.search(), "puzzle");
    browser.set_search("");
    assert_eq!(browser.search(), "");
    browser.set_filter(Some(FileKind::Folder));
    assert_eq!(browser.filter(), Some(FileKind::Folder));
    browser.set_filter(None);
    assert_eq!(browser.filter(), None);
}
