use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::{ParseNoteKind, split_games};
use shakmaty::Position;

use super::decode_text::{self, encode_windows_1252};
use super::index_games::summarize_game;
use super::*;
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

#[test]
fn file_text_decodes_utf8_with_and_without_bom_and_keeps_format() {
    let plain = FileText::decode(Path::new("a"), b"1. e4 *\r\n".to_vec(), stamp(1)).unwrap();
    assert_eq!(plain.text(), "1. e4 *\r\n");
    assert_eq!(plain.encoding(), TextEncoding::Utf8);
    assert!(!plain.has_bom());
    assert_eq!(plain.line_ending(), LineEnding::CrLf);
    assert_eq!(plain.stamp(), stamp(1));

    let mut bytes = vec![0xef, 0xbb, 0xbf];
    bytes.extend_from_slice("Überraschung\r1. e4 *".as_bytes());
    let bom = FileText::decode(Path::new("a"), bytes, stamp(2)).unwrap();
    assert_eq!(bom.text(), "Überraschung\r1. e4 *");
    assert_eq!(bom.encoding(), TextEncoding::Utf8);
    assert!(bom.has_bom());
    assert_eq!(bom.line_ending(), LineEnding::Cr);
}

#[test]
fn file_text_decodes_windows_1252_and_mixed_line_endings() {
    let bytes = b"[White \"M\xfcller\"]\n\n1. e4 *\r\n2. d4 *\r";
    let file = FileText::decode(Path::new("legacy"), bytes.to_vec(), stamp(3)).unwrap();
    assert!(file.text().contains("Müller"));
    assert_eq!(file.encoding(), TextEncoding::Windows1252);
    assert!(!file.has_bom());
    assert_eq!(file.line_ending(), LineEnding::Lf);
    let bom = [0xef, 0xbb, 0xbf, 0xff];
    let decoded = FileText::decode(Path::new("bom-legacy"), bom.to_vec(), stamp(4)).unwrap();
    assert!(decoded.has_bom());
    assert_eq!(decoded.encoding(), TextEncoding::Windows1252);
    assert!(decoded.text().contains('ÿ'));
}

#[test]
fn utf16_byte_order_marks_are_refused_with_a_typed_error() {
    for bytes in [&[0xff, 0xfe, 0x41, 0x00][..], &[0xfe, 0xff, 0x00, 0x41][..]] {
        let error = FileText::decode(Path::new("wide.pgn"), bytes.to_vec(), stamp(0)).unwrap_err();
        assert!(matches!(error, OpenGameError::Utf16(_)));
    }
}

#[test]
fn line_ending_detection_uses_the_dominant_or_first_tie() {
    assert_eq!(decode_text::detect_line_ending("1. e4 *"), LineEnding::Lf);
    assert_eq!(
        decode_text::detect_line_ending("a\r\nb\r\nc\n"),
        LineEnding::CrLf
    );
    assert_eq!(decode_text::detect_line_ending("a\nb\r\n"), LineEnding::Lf);
    assert_eq!(
        decode_text::detect_line_ending("a\rb\rc\r\n"),
        LineEnding::Cr
    );
    assert_eq!(
        decode_text::detect_line_ending("a\r\nb\rc\r\n"),
        LineEnding::CrLf
    );
    assert_eq!(
        decode_text::detect_line_ending("a\r\nb\rc\n"),
        LineEnding::Lf
    );
}

#[test]
fn windows_1252_encoding_round_trips_special_characters() {
    let sample = "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸÿ\u{81}\u{8d}\u{8f}\u{90}\u{9d}";
    let bytes = encode_windows_1252(sample).unwrap();
    assert_eq!(
        encode_text(sample, TextEncoding::Windows1252).unwrap(),
        bytes
    );
    assert_eq!(
        FileText::decode(Path::new("x"), bytes, stamp(0))
            .unwrap()
            .text(),
        sample
    );
    assert_eq!(encode_windows_1252("Ж"), Err('Ж'));
    assert_eq!(encode_windows_1252("Ā"), Err('Ā'));
    assert_eq!(encode_text("ok", TextEncoding::Utf8).unwrap(), b"ok");
    assert_eq!(encode_windows_1252("\u{80}"), Err('\u{80}'));
    assert_eq!(encode_windows_1252("\u{7f}"), Ok(vec![0x7f]));
}

#[test]
fn windows_1252_encoding_accepts_exactly_the_latin1_and_extra_characters() {
    for code in 0..=0xff_u32 {
        let ch = char::from_u32(code).unwrap();
        let expected =
            !(0x80..=0x9f).contains(&code) || matches!(code, 0x81 | 0x8d | 0x8f | 0x90 | 0x9d);
        assert_eq!(
            encode_windows_1252(&ch.to_string()).is_ok(),
            expected,
            "{code}"
        );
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
        Err(OpenGameError::GameOutOfRange { index: 2, count: 2 })
    ));
}

fn split_slice(source: &str, index: usize) -> &str {
    let ranges = split_games(source);
    source.get(ranges[index].clone()).unwrap()
}

#[test]
fn summary_tags_match_the_parsed_game_for_every_domain_fixture() {
    let corpus = include_str!("../../../domain/tests/fixtures/corpus.jsonl");
    for line in corpus.lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        let pgn = value[0].as_str().unwrap();
        assert_summary_matches_tags(pgn);
    }
    let cases = include_str!("../../../domain/tests/fixtures/cases.json");
    let root: serde_json::Value = serde_json::from_str(cases).unwrap();
    for fixture in root["fixtures"].as_array().unwrap() {
        let pgn = fixture["input"]["pgn"].as_str().unwrap();
        if split_games(pgn).is_empty() {
            assert!(
                kingfisher_domain::parse_pgn::parse_game(pgn)
                    .tree
                    .tags()
                    .is_empty()
            );
        } else {
            assert_summary_matches_tags(pgn);
        }
    }
}

fn assert_summary_matches_tags(pgn: &str) {
    let ranges = split_games(pgn);
    assert!(!ranges.is_empty(), "{pgn}");
    for (index, range) in ranges.iter().enumerate() {
        let slice = pgn.get(range.clone()).unwrap();
        let parsed = kingfisher_domain::parse_pgn::parse_game(slice);
        let summary = summarize_game(pgn, range, index);
        let tags = parsed.tree.tags();
        let value = |name: &str| {
            tags.iter()
                .rev()
                .find(|tag| tag.name == name)
                .map(|tag| tag.value.clone())
        };
        assert_eq!(
            summary.white,
            value("White").unwrap_or_else(|| "?".into()),
            "{pgn}"
        );
        assert_eq!(
            summary.black,
            value("Black").unwrap_or_else(|| "?".into()),
            "{pgn}"
        );
        assert_eq!(
            summary.event,
            value("Event").unwrap_or_else(|| "?".into()),
            "{pgn}"
        );
        assert_eq!(
            summary.date,
            value("Date").unwrap_or_else(|| "????.??.??".into()),
            "{pgn}"
        );
        assert_eq!(
            summary.round,
            value("Round").unwrap_or_else(|| "?".into()),
            "{pgn}"
        );
        let result = value("Result")
            .and_then(|token| Outcome::from_token(&token))
            .unwrap_or(Outcome::Unknown);
        assert_eq!(summary.result, result, "{pgn}");
    }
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

#[test]
fn pasted_pgn_and_leading_bom_open_the_first_game() {
    let pgn = open_pasted("\u{feff} [Event \"X\"]\n\n1. e4 e5 * ").unwrap();
    assert_eq!(pgn.len(), 1);
    assert_eq!(pgn[0].tree.main_line().count(), 3);
    let multi = open_pasted("1. e4 *\n\n1. d4 *").unwrap();
    assert_eq!(multi.len(), 2);
    assert_eq!(multi[1].tree.main_line().count(), 2);
    let brackets = open_pasted("[Event \"A\"]\n1. e4 *").unwrap();
    assert_eq!(brackets[0].tree.tags().len(), 1);
}

#[test]
fn pasted_fen_builds_an_empty_tree_at_that_start() {
    let fen = "4k3/8/8/8/8/8/8/4K3 w - - 0 1";
    let position = open_pasted(fen).unwrap();
    assert_eq!(position[0].tree.start().fen(), fen);
    assert!(position[0].notes.is_empty());
    let with_newline = open_pasted("4k3/8/8/8/8/8/8/4K3 w - - 0 1\n").unwrap();
    assert_eq!(with_newline[0].tree.start().fen(), fen);
    let partial = open_pasted("4k3/8/8/8/8/8/8/4K3 w").unwrap();
    let partial_pos = partial[0].tree.start().position();
    assert_eq!(partial_pos.turn(), shakmaty::Color::White);
    assert_eq!(partial_pos.fullmoves().get(), 1);
    assert_eq!(partial_pos.halfmoves(), 0);
    let five = open_pasted("4k3/8/8/8/8/8/8/4K3 w - - 3").unwrap();
    assert_eq!(five[0].tree.start().position().halfmoves(), 3);
    assert_eq!(five[0].tree.start().position().fullmoves().get(), 1);
}

#[test]
fn pasted_empty_and_invalid_fen_are_typed_errors() {
    assert!(matches!(open_pasted("   "), Err(OpenGameError::NoGame)));
    let error = open_pasted("8/8/8/8/8/8/8/8 w - - 0 1").unwrap_err();
    assert!(matches!(error, OpenGameError::InvalidFen(_)));
    assert!(error.to_string().contains("invalid FEN"));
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

fn parse_args(args: &[&str], cwd: &str) -> CommandLine {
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
fn game_key_matches_exact_text() {
    let key = GameKey::of_text("1. e4 *");
    assert!(key.matches("1. e4 *"));
    assert!(!key.matches("1. e4 * "));
}

#[test]
fn normalizing_line_endings_replaces_every_style() {
    assert_eq!(
        normalize_line_endings("a\r\nb\rc\n", LineEnding::Lf),
        "a\nb\nc\n"
    );
    assert_eq!(normalize_line_endings("a\r\nb", LineEnding::CrLf), "a\r\nb");
    assert_eq!(normalize_line_endings("a\n", LineEnding::Cr), "a\r");
    assert_eq!(LineEnding::Cr.as_str(), "\r");
}

#[test]
fn file_stamp_exposes_its_parts_and_compares_content_only() {
    let mut value = stamp(1);
    assert!(value.has_same_content(&FileStamp::new(99, None, [1; 32])));
    assert_eq!(value.len(), 7);
    assert!(!value.is_empty());
    assert!(FileStamp::new(0, None, [0; 32]).is_empty());
    value = FileStamp::new(1, Some(2), [3; 32]);
    assert_eq!(value.len(), 1);
    assert_eq!(value.modified_nanos(), Some(2));
    assert_eq!(value.sha256(), [3; 32]);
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
fn canonical_windows_prefixes_are_removed_for_display_and_storage() {
    let drive = Path::new(r"\\?\C:\games\a.pgn");
    assert_eq!(
        clean_canonical_path(drive, true),
        PathBuf::from(r"C:\games\a.pgn")
    );
    let unc = Path::new(r"\\?\UNC\server\share\a.pgn");
    assert_eq!(
        clean_canonical_path(unc, true),
        PathBuf::from(r"\\server\share\a.pgn")
    );
    assert_eq!(clean_canonical_path(drive, false), drive.to_path_buf());
    let plain = Path::new(r"C:\games\a.pgn");
    assert_eq!(clean_canonical_path(plain, true), plain.to_path_buf());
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
