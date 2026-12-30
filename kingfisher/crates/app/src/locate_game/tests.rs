use std::path::{Path, PathBuf};

use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::split_games;

use super::list_games::summarize_game;
use super::read_text::{self, encode_windows_1252};
use super::*;

fn stamp(seed: u8) -> FileStamp {
    FileStamp::new(7, Some(11), [seed; 32])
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
        assert!(matches!(error, LocateGameError::Utf16(_)));
    }
}

#[test]
fn line_ending_detection_uses_the_dominant_or_first_tie() {
    assert_eq!(read_text::detect_line_ending("1. e4 *"), LineEnding::Lf);
    assert_eq!(
        read_text::detect_line_ending("a\r\nb\r\nc\n"),
        LineEnding::CrLf
    );
    assert_eq!(read_text::detect_line_ending("a\nb\r\n"), LineEnding::Lf);
    assert_eq!(read_text::detect_line_ending("a\rb\rc\r\n"), LineEnding::Cr);
    assert_eq!(
        read_text::detect_line_ending("a\r\nb\rc\r\n"),
        LineEnding::CrLf
    );
    assert_eq!(read_text::detect_line_ending("a\r\nb\rc\n"), LineEnding::Lf);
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

struct OnePath(PathBuf);

impl serde::Serialize for OnePath {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        super::store_path::serialize_path(&self.0, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for OnePath {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self(super::store_path::deserialize_path(deserializer)?))
    }
}

#[derive(Debug)]
struct ManyPaths(Vec<PathBuf>);

impl serde::Serialize for ManyPaths {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        super::store_path::serialize_paths(&self.0, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for ManyPaths {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self(super::store_path::deserialize_paths(deserializer)?))
    }
}

#[test]
fn stored_paths_round_trip_text_and_raw_platform_units() {
    let text = OnePath(PathBuf::from("plain.pgn"));
    let json = serde_json::to_string(&text).unwrap();
    assert_eq!(json, "\"plain.pgn\"");
    let restored: OnePath = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.0, text.0);
    let list = ManyPaths(vec![PathBuf::from("a"), PathBuf::from("b")]);
    let json = serde_json::to_string(&list).unwrap();
    let restored: ManyPaths = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.0, list.0);
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let raw = PathBuf::from(OsString::from_vec(b"a\xff.pgn".to_vec()));
        let one = OnePath(raw.clone());
        let json = serde_json::to_string(&one).unwrap();
        assert!(json.contains("\"unix\""));
        let restored: OnePath = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.0, raw);
        let list = ManyPaths(vec![raw.clone()]);
        let json = serde_json::to_string(&list).unwrap();
        let restored: ManyPaths = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.0, vec![raw]);
    }
}

#[test]
fn stored_paths_report_nul_foreign_platform_and_wrong_shape_errors() {
    let bad = OnePath(PathBuf::from("bad\0path"));
    assert!(serde_json::to_string(&bad).is_err());
    assert!(serde_json::from_str::<OnePath>("\"bad\\u0000path\"").is_err());
    assert!(serde_json::from_str::<OnePath>("{\"windows\":[97]}").is_err());
    assert!(serde_json::from_str::<OnePath>("42").is_err());
    let list = ManyPaths(vec![PathBuf::from("bad\0path")]);
    assert!(serde_json::to_string(&list).is_err());
    let error = serde_json::from_str::<ManyPaths>("\"not a list\"").unwrap_err();
    assert!(error.to_string().contains("list of stored paths"));
    assert!(serde_json::from_str::<ManyPaths>("[{\"windows\":[97]}]").is_err());
    assert!(serde_json::from_str::<ManyPaths>("\"bad\\u0000path\"").is_err());
}

#[test]
fn locating_on_an_empty_file_requires_index_zero_and_an_empty_key() {
    use super::find_place::{Located, locate_game};

    let place = |index: usize, key: GameKey| FilePlace {
        path: PathBuf::from("empty.pgn"),
        index,
        key,
        stamp: stamp(1),
    };
    let empty_key = GameKey::of_text("");
    let other_key = GameKey::of_text("1. e4 *");
    assert_eq!(locate_game("", &place(0, empty_key)), Located::Empty);
    assert_eq!(locate_game("", &place(0, other_key)), Located::Missing);
    assert_eq!(locate_game("", &place(1, empty_key)), Located::Missing);
}

#[test]
fn write_order_keeps_its_value_and_compares_in_rising_order() {
    let first = WriteOrder::new(1);
    let second = WriteOrder::new(2);
    assert_eq!(first.get(), 1);
    assert_eq!(second.get(), 2);
    assert!(first < second);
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
