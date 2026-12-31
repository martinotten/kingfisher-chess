use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::{ParseNoteKind, split_games};

use super::*;
use crate::locate_game::{
    FilePlace, FileStamp, GameKey, GameSummary, LineEnding, OpenedFile, TextEncoding,
};
use crate::remember_choice::{ChoiceStore, MemoryStore};

fn stamp(seed: u8) -> FileStamp {
    FileStamp::new(7, Some(11), [seed; 32])
}

struct FakeReader {
    files: Mutex<HashMap<PathBuf, Result<FileBytes, ErrorKind>>>,
    available: Mutex<Vec<PathBuf>>,
}

#[derive(Clone)]
enum ErrorKind {
    NotFound,
    IsDirectory,
    PermissionDenied,
    TooLarge,
    Io,
}

impl FakeReader {
    fn new() -> Self {
        Self {
            files: Mutex::new(HashMap::new()),
            available: Mutex::new(Vec::new()),
        }
    }

    fn insert(&self, path: &str, bytes: Vec<u8>, stamp: FileStamp) {
        let path = PathBuf::from(path);
        self.files
            .lock()
            .unwrap()
            .insert(path.clone(), Ok(FileBytes { path, bytes, stamp }));
    }

    fn insert_error(&self, path: &str, error: ErrorKind) {
        self.files
            .lock()
            .unwrap()
            .insert(PathBuf::from(path), Err(error));
    }

    fn mark_available(&self, path: &str) {
        self.available.lock().unwrap().push(PathBuf::from(path));
    }
}

impl GameFileReader for FakeReader {
    fn read_file(&self, path: &Path) -> Result<FileBytes, OpenGameError> {
        let files = self.files.lock().unwrap();
        match files.get(path) {
            Some(Ok(file)) => Ok(file.clone()),
            Some(Err(ErrorKind::NotFound)) | None => {
                Err(OpenGameError::NotFound(path.to_path_buf()))
            }
            Some(Err(ErrorKind::IsDirectory)) => {
                Err(OpenGameError::IsDirectory(path.to_path_buf()))
            }
            Some(Err(ErrorKind::PermissionDenied)) => {
                Err(OpenGameError::PermissionDenied(path.to_path_buf()))
            }
            Some(Err(ErrorKind::TooLarge)) => Err(OpenGameError::TooLarge {
                path: path.to_path_buf(),
                size: 3,
            }),
            Some(Err(ErrorKind::Io)) => Err(OpenGameError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::other("boom"),
            }),
        }
    }

    fn is_file(&self, path: &Path) -> bool {
        self.available
            .lock()
            .unwrap()
            .iter()
            .any(|item| item == path)
    }
}

fn two_game_source() -> String {
    "% escape line\r\n[Event \"Open\"]\r\n[White \"Müller\"]\r\n[Black \"B\\\"ob\"]\r\n[Date \"2024.01.02\"]\r\n[Round \"3\"]\r\n[Result \"1-0\"]\r\n\r\n1. e4 e5 1-0\r\n\r\n[Event \"Only Tags\"]\r\n[White \"Ś\"]\r\n[Result \"bad\"]\r\n[Annotator \"someone\"]\r\n\r\n1. Xx5 *\r\n".to_owned()
}

fn opened_two_games() -> (FakeReader, OpenedFile) {
    let reader = FakeReader::new();
    reader.insert("games.pgn", two_game_source().into_bytes(), stamp(9));
    let opened = open_file(&reader, Path::new("games.pgn")).unwrap();
    (reader, opened)
}

#[test]
fn open_file_indexes_headers_and_builds_labels() {
    let (_, opened) = opened_two_games();
    assert_eq!(opened.path(), &PathBuf::from("games.pgn"));
    assert_eq!(opened.len(), 2);
    assert!(!opened.is_empty());
    assert_eq!(first_game(&opened).label(), "1. Müller – B\"ob");
}

fn first_game(opened: &OpenedFile) -> &GameSummary {
    &opened.games()[0]
}

#[test]
fn open_file_keeps_encoding_line_endings_and_header_fields() {
    let (_, opened) = opened_two_games();
    assert_eq!(opened.file().encoding(), TextEncoding::Utf8);
    assert_eq!(opened.file().line_ending(), LineEnding::CrLf);
    let first = first_game(&opened);
    assert_eq!(first.event, "Open");
    assert_eq!(first.date, "2024.01.02");
    assert_eq!(first.round, "3");
    assert_eq!(first.result, Outcome::WhiteWins);
}

#[test]
fn open_file_defaults_missing_headers_and_reads_bad_result_as_unknown() {
    let (_, opened) = opened_two_games();
    let second = &opened.games()[1];
    assert_eq!(second.white, "Ś");
    assert_eq!(second.black, "?");
    assert_eq!(second.event, "Only Tags");
    assert_eq!(second.date, "????.??.??");
    assert_eq!(second.round, "?");
    assert_eq!(second.result, Outcome::Unknown);
}

#[test]
fn open_file_steps_to_neighbouring_game_indices() {
    let (_, opened) = opened_two_games();
    assert_eq!(opened.next_index(0), Some(1));
    assert_eq!(opened.next_index(1), None);
    assert_eq!(opened.previous_index(1), Some(0));
    assert_eq!(opened.previous_index(0), None);
    assert_eq!(opened.previous_index(9), None);
}

#[test]
fn open_file_parses_one_game_with_absolute_note_offsets_and_place() {
    let (_, opened) = opened_two_games();
    let source = two_game_source();
    let game = opened.open_game(1).unwrap();
    assert_eq!(game.index, 1);
    assert!(
        game.notes
            .iter()
            .any(|note| note.kind == ParseNoteKind::IllegalMove)
    );
    let offset = game.notes.first().unwrap().offset;
    assert!(offset > 0);
    assert_eq!(game.place.key, GameKey::of_text(split_slice(&source, 1)));
    assert_eq!(game.place.path, PathBuf::from("games.pgn"));
    assert_eq!(game.place.stamp, stamp(9));
    assert!(matches!(
        opened.open_game(2),
        Err(crate::locate_game::LocateGameError::GameOutOfRange { index: 2, count: 2 })
    ));
}

fn split_slice(source: &str, index: usize) -> &str {
    let ranges = split_games(source);
    source.get(ranges[index].clone()).unwrap()
}

#[test]
fn empty_and_whitespace_files_open_as_one_new_game_at_that_path() {
    for bytes in [Vec::new(), b" \r\n\t".to_vec()] {
        let reader = FakeReader::new();
        reader.insert("empty.pgn", bytes, stamp(0));
        let opened = open_file(&reader, Path::new("empty.pgn")).unwrap();
        assert_eq!(opened.len(), 1);
        assert_eq!(opened.games()[0].label(), "1. ? – ?");
        let place = opened.place(0).unwrap();
        assert_eq!(place.index, 0);
        assert_eq!(place.key, GameKey::of_text(""));
        assert_eq!(place.path, PathBuf::from("empty.pgn"));
        let game = opened.open_game(0).unwrap();
        assert_eq!(
            game.tree.start().fen(),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
        assert!(opened.place(1).is_err());
        assert!(opened.open_game(1).is_err());
    }
}

fn error_reader(name: &str, kind: ErrorKind) -> (FakeReader, String) {
    let reader = FakeReader::new();
    reader.insert_error(name, kind);
    (reader, name.to_owned())
}

#[test]
fn open_file_passes_not_found_and_directory_through() {
    let (reader, name) = error_reader("missing", ErrorKind::NotFound);
    assert!(matches!(
        open_file(&reader, Path::new(&name)),
        Err(OpenGameError::NotFound(_))
    ));
    let (reader, name) = error_reader("dir", ErrorKind::IsDirectory);
    let error = open_file(&reader, Path::new(&name)).unwrap_err();
    assert!(matches!(error, OpenGameError::IsDirectory(_)));
    assert!(!error.to_string().is_empty());
}

#[test]
fn open_file_passes_permission_and_size_limits_through() {
    let (reader, name) = error_reader("denied", ErrorKind::PermissionDenied);
    assert!(matches!(
        open_file(&reader, Path::new(&name)),
        Err(OpenGameError::PermissionDenied(_))
    ));
    let (reader, name) = error_reader("huge", ErrorKind::TooLarge);
    assert!(matches!(
        open_file(&reader, Path::new(&name)),
        Err(OpenGameError::TooLarge { .. })
    ));
}

#[test]
fn open_file_wraps_other_io_failures_typed() {
    let (reader, name) = error_reader("io", ErrorKind::Io);
    let error = open_file(&reader, Path::new(&name)).unwrap_err();
    assert!(matches!(error, OpenGameError::Io { .. }));
    assert!(error.to_string().contains("boom"));
}

fn filled_recent() -> (MemoryStore, RecentFiles, FakeReader) {
    let store = MemoryStore::new();
    let (mut recent, replaced) = RecentFiles::load(&store);
    assert!(!replaced);
    let reader = FakeReader::new();
    for index in 0..14_u32 {
        let path = PathBuf::from(format!("/games/{index}.pgn"));
        recent.record(path, &store).unwrap();
    }
    (store, recent, reader)
}

#[test]
fn recent_remember_updates_memory_without_writing_the_store() {
    let store = MemoryStore::new();
    let mut recent = RecentFiles::default();
    recent.remember(PathBuf::from("/games/a.pgn"));
    recent.remember(PathBuf::from("/games/b.pgn"));
    recent.remember(PathBuf::from("/games/a.pgn"));
    assert_eq!(
        recent.paths(),
        &[PathBuf::from("/games/a.pgn"), PathBuf::from("/games/b.pgn")]
    );
    assert!(store.read(crate::open_game::RECENT_KEY).is_none());
}

#[test]
fn recent_files_keep_the_ten_newest_in_deduplicated_order() {
    let (store, mut recent, _) = filled_recent();
    assert_eq!(recent.paths().len(), RECENT_LIMIT);
    assert_eq!(recent.paths()[0], PathBuf::from("/games/13.pgn"));
    assert_eq!(recent.paths()[9], PathBuf::from("/games/4.pgn"));
    recent
        .record(PathBuf::from("/games/7.pgn"), &store)
        .unwrap();
    assert_eq!(recent.paths()[0], PathBuf::from("/games/7.pgn"));
    assert_eq!(recent.paths().len(), RECENT_LIMIT);
}

#[test]
fn recent_files_mark_missing_files_without_dropping_them() {
    let (_, recent, reader) = filled_recent();
    reader.mark_available("/games/13.pgn");
    let entries = recent.entries(&reader);
    assert_eq!(entries.len(), RECENT_LIMIT);
    assert!(
        entries
            .iter()
            .any(|entry| entry.available && entry.path == Path::new("/games/13.pgn"))
    );
    assert_eq!(
        entries.iter().filter(|entry| !entry.available).count(),
        RECENT_LIMIT - 1
    );
}

#[test]
fn recent_files_remove_persists_the_shorter_list() {
    let (store, mut recent, _) = filled_recent();
    recent.remove(Path::new("/games/13.pgn"), &store).unwrap();
    assert!(!recent.paths().contains(&PathBuf::from("/games/13.pgn")));
    let (reloaded, replaced) = RecentFiles::load(&store);
    assert!(!replaced);
    assert_eq!(reloaded.paths().len(), RECENT_LIMIT - 1);
}

#[test]
fn recent_files_invalid_stored_values_fall_back_to_default() {
    let store = MemoryStore::new();
    let too_many: Vec<PathBuf> = (0..RECENT_LIMIT + 1)
        .map(|index| PathBuf::from(format!("/{index}.pgn")))
        .collect();
    store
        .write(RECENT_KEY, &serde_json::to_string(&too_many).unwrap())
        .unwrap();
    let (recent, replaced) = RecentFiles::load(&store);
    assert!(replaced);
    assert!(recent.paths().is_empty());
    let empty_path = vec![PathBuf::from("")];
    store
        .write(RECENT_KEY, &serde_json::to_string(&empty_path).unwrap())
        .unwrap();
    assert!(RecentFiles::load(&store).1);
    store.write(RECENT_KEY, "not json").unwrap();
    assert!(RecentFiles::load(&store).1);
}

fn parse_args(args: &[&str], cwd: &str) -> Launch {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    parse_command_line(&args, Path::new(cwd))
}

#[test]
fn command_line_parses_options_relative_paths_and_double_dash() {
    let parsed = parse_args(&["--flag", "relative.pgn", "--", "-literal.pgn"], "/work");
    assert_eq!(
        parsed.paths,
        vec![
            PathBuf::from("/work/relative.pgn"),
            PathBuf::from("/work/-literal.pgn")
        ]
    );
    let absolute = parse_args(&["/abs.pgn"], "/work");
    assert_eq!(absolute.paths, vec![PathBuf::from("/abs.pgn")]);
}

#[test]
fn command_line_decodes_file_urls() {
    let parsed = parse_args(
        &[
            "file:///tmp/a%20b.pgn?x=1#frag",
            "file:///tmp/%2f.pgn",
            "file://localhost/tmp/c.pgn",
        ],
        "/work",
    );
    assert_eq!(
        parsed.paths,
        vec![
            PathBuf::from("/tmp/a b.pgn"),
            PathBuf::from("/tmp//.pgn"),
            PathBuf::from("/tmp/c.pgn")
        ]
    );
    assert!(parsed.errors.is_empty());
}

fn single_error(arg: &str) -> OpenGameError {
    let parsed = parse_args(&[arg], "/work");
    assert!(parsed.paths.is_empty(), "{arg}");
    assert_eq!(parsed.errors.len(), 1, "{arg}");
    parsed.errors.into_iter().next().unwrap()
}

#[test]
fn command_line_rejects_remote_and_http_urls() {
    for arg in ["file://remote/tmp/d.pgn", "https://example.com/game"] {
        let error = single_error(arg);
        assert!(matches!(error, OpenGameError::UnsupportedUrl(_)), "{arg}");
    }
}

#[test]
fn command_line_rejects_bad_percent_escapes_and_non_utf8() {
    for arg in ["file:///tmp/%ZZ.pgn", "file:///tmp/%FF.pgn"] {
        let error = single_error(arg);
        assert!(matches!(error, OpenGameError::InvalidPath(_)), "{arg}");
    }
}

#[test]
fn command_line_handles_empty_bare_and_host_only_urls() {
    let empty = parse_args(&[""], "");
    assert!(empty.paths.is_empty());
    assert_eq!(empty.errors.len(), 1);
    let bare = parse_args(&["file://"], "/work");
    assert_eq!(bare.paths, vec![PathBuf::from("/")]);
    let host_only = parse_args(&["file://host"], "/work");
    assert!(host_only.paths.is_empty());
    assert_eq!(host_only.errors.len(), 1);
}

#[test]
fn links_of_the_browser_name_a_game_on_the_web() {
    let parsed = parse_args(
        &[
            "kingfisher-chess://import?url=https%3A%2F%2Flichess.org%2Fabcdefgh%3Fa%3D1",
            "Kingfisher-Chess://IMPORT/?x=1&url=http://chess.com/game/live/42",
            "one.pgn",
        ],
        "/work",
    );
    let links = [
        "https://lichess.org/abcdefgh?a=1",
        "http://chess.com/game/live/42",
    ];
    assert_eq!(parsed.links, links);
    assert_eq!(parsed.paths, [PathBuf::from("/work/one.pgn")]);
    assert!(parsed.errors.is_empty());
}

#[test]
fn other_links_are_refused() {
    for link in [
        "kingfisher-chess://import",
        "kingfisher-chess://import?url=",
        "kingfisher-chess://import?url=file:///etc/passwd",
        "kingfisher-chess://delete?url=https://lichess.org/abcdefgh",
        "kingfisher-chess://",
        "other-chess://import?url=https://lichess.org/abcdefgh",
    ] {
        let error = single_error(link);
        assert!(matches!(error, OpenGameError::UnsupportedUrl(_)), "{link}");
    }
    let literal = parse_args(&["--", "kingfisher-chess://import"], "/work");
    assert_eq!(literal.paths.len(), 1);
}

#[test]
fn dropped_paths_keep_only_pgn_extension_regardless_of_case() {
    let kept = filter_dropped(vec![
        PathBuf::from("a.pgn"),
        PathBuf::from("b.PGN"),
        PathBuf::from("c.txt"),
        PathBuf::from("pgn"),
    ]);
    assert_eq!(kept, vec![PathBuf::from("a.pgn"), PathBuf::from("b.PGN")]);
}

#[test]
fn file_urls_handle_windows_drive_paths_but_keep_posix_leading_slashes() {
    assert_eq!(
        parse_file_url_for("file:///C:/a.pgn", true).unwrap(),
        PathBuf::from("C:/a.pgn")
    );
    assert_eq!(
        parse_file_url_for("file:///C:/a.pgn", false).unwrap(),
        PathBuf::from("/C:/a.pgn")
    );
    assert_eq!(
        parse_file_url_for("file://localhost/C%3A/a.pgn", true).unwrap(),
        PathBuf::from("C:/a.pgn")
    );
    assert_eq!(
        parse_file_url_for("file:///tmp/a.pgn", true).unwrap(),
        PathBuf::from("/tmp/a.pgn")
    );
}

#[test]
fn file_urls_handle_unc_only_on_windows() {
    assert_eq!(
        parse_file_url_for("file://server/share/a.pgn", true).unwrap(),
        PathBuf::from("//server/share/a.pgn")
    );
    assert!(matches!(
        parse_file_url_for("file://server/share/a.pgn", false),
        Err(OpenGameError::UnsupportedUrl(_))
    ));
    assert!(matches!(
        parse_file_url_for("https://example.com/a.pgn", true),
        Err(OpenGameError::UnsupportedUrl(_))
    ));
    let windows_args: Vec<OsString> = ["file:///C:/a.pgn"].iter().map(OsString::from).collect();
    let parsed = parse_command_line_for(&windows_args, Path::new("/work"), true);
    assert_eq!(parsed.paths, vec![PathBuf::from("C:/a.pgn")]);
}

#[test]
fn cloned_opened_files_share_one_decoded_text() {
    let reader = FakeReader::new();
    reader.insert("games.pgn", two_game_source().into_bytes(), stamp(9));
    let opened = open_file(&reader, Path::new("games.pgn")).unwrap();
    let clone = opened.clone();
    assert!(std::ptr::eq(opened.file(), clone.file()));
    assert_eq!(clone.len(), opened.len());
}

#[test]
fn open_file_refuses_utf16_and_open_error_converts_locate_errors() {
    let reader = FakeReader::new();
    reader.insert("wide.pgn", vec![0xff, 0xfe, 0x41, 0x00], stamp(0));
    assert!(matches!(
        open_file(&reader, Path::new("wide.pgn")),
        Err(OpenGameError::Utf16(_))
    ));
    let converted = OpenGameError::from(crate::locate_game::LocateGameError::Utf16(PathBuf::from(
        "wide.pgn",
    )));
    assert!(matches!(converted, OpenGameError::Utf16(_)));
    let converted = OpenGameError::from(crate::locate_game::LocateGameError::GameOutOfRange {
        index: 2,
        count: 1,
    });
    assert!(matches!(
        converted,
        OpenGameError::GameOutOfRange { index: 2, count: 1 }
    ));
}

#[test]
fn remember_recent_paths_follow_file_and_folder_renames() {
    use crate::open_game::RecentFiles;
    let mut recent = RecentFiles::default();
    recent.remember(PathBuf::from("/games/books/a.pgn"));
    recent.remember(PathBuf::from("/games/other.pgn"));
    recent.remember(PathBuf::from("/games/books/b.pgn"));
    recent.rename_path(
        std::path::Path::new("/games/books"),
        std::path::Path::new("/games/library"),
    );
    assert_eq!(
        recent.paths(),
        [
            PathBuf::from("/games/library/b.pgn"),
            PathBuf::from("/games/other.pgn"),
            PathBuf::from("/games/library/a.pgn"),
        ]
    );
}

fn step(reader: &FakeReader, place: &FilePlace, neighbour: Neighbour) -> Option<String> {
    let opened = open_neighbour(reader, place, neighbour).unwrap()?;
    assert_eq!(opened.place.index, opened.index);
    let white = opened.tree.tags().iter().find(|tag| tag.name == "White");
    white.map(|tag| tag.value.clone())
}

fn named_games(names: &[&str]) -> Vec<u8> {
    let games = names
        .iter()
        .map(|name| format!("[White \"{name}\"]\n\n1. e4 *\n\n"));
    games.collect::<String>().into_bytes()
}

#[test]
fn neighbours_follow_the_order_of_the_file_and_end_at_its_edges() {
    let reader = FakeReader::new();
    reader.insert("a.pgn", named_games(&["Anna", "Ben", "Cleo"]), stamp(1));
    let file = open_file(&reader, Path::new("a.pgn")).unwrap();
    let middle = file.place(1).unwrap();
    assert_eq!(step(&reader, &middle, Neighbour::Previous).unwrap(), "Anna");
    assert_eq!(step(&reader, &middle, Neighbour::Next).unwrap(), "Cleo");
    assert_eq!(
        step(&reader, &file.place(0).unwrap(), Neighbour::Previous),
        None
    );
    assert_eq!(
        step(&reader, &file.place(2).unwrap(), Neighbour::Next),
        None
    );
}

#[test]
fn neighbours_are_counted_from_where_the_game_is_now() {
    let reader = FakeReader::new();
    reader.insert("a.pgn", named_games(&["Anna", "Ben", "Cleo"]), stamp(1));
    let place = open_file(&reader, Path::new("a.pgn"))
        .unwrap()
        .place(1)
        .unwrap();
    // Another program put two games before the opened one.
    let names = ["New", "Newer", "Anna", "Ben", "Cleo"];
    reader.insert("a.pgn", named_games(&names), stamp(2));
    assert_eq!(step(&reader, &place, Neighbour::Next).unwrap(), "Cleo");
    // The opened game was changed elsewhere: its old number still counts.
    reader.insert("a.pgn", named_games(&["Anna", "Benno", "Cleo"]), stamp(3));
    assert_eq!(step(&reader, &place, Neighbour::Next).unwrap(), "Cleo");
    // The file became shorter than the old number.
    reader.insert("a.pgn", named_games(&["Zoe"]), stamp(4));
    assert_eq!(step(&reader, &place, Neighbour::Previous), None);
    assert_eq!(step(&reader, &place, Neighbour::Next), None);
}

#[test]
fn a_missing_file_has_no_neighbours_but_a_reason() {
    let reader = FakeReader::new();
    reader.insert("a.pgn", named_games(&["Anna", "Ben"]), stamp(1));
    let place = open_file(&reader, Path::new("a.pgn"))
        .unwrap()
        .place(0)
        .unwrap();
    reader.insert_error("a.pgn", ErrorKind::NotFound);
    let result = open_neighbour(&reader, &place, Neighbour::Next);
    assert!(matches!(result, Err(OpenGameError::NotFound(_))));
}
