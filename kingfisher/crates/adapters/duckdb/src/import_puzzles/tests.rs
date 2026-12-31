#![allow(
    clippy::cognitive_complexity,
    reason = "tests assemble CSV fixtures and assertions directly"
)]
#![allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "behaviour tests follow whole multi-step flows"
)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use duckdb::Connection;
use kingfisher_app::import_puzzles::{
    ImportEvent, ImportJob, ImportPuzzlesError, ImportPuzzlesPort, ImportSummary, InvalidLineReason,
};
use kingfisher_app::run_jobs::Cancel;
use tempfile::tempdir;

use super::DuckDbPuzzleImporter;
use super::create_target::TargetFile;
use super::describe_schema;
use super::describe_schema::{MapDatabase, MapIo};
use super::parse_batch::parse_record;
use super::read_csv::{CsvStream, RawCsvRecord, parse_fields};

const HEADER: &str = "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags,DailyDate";
const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn line(id: &str, fen: &str, moves: &str, rating: u16, themes: &str) -> String {
    format!("{id},{fen},{moves},{rating},50,80,100,{themes},https://example.org,opening,")
}

fn sample_csv() -> String {
    format!(
        "{HEADER}\r\n{}\r\n{}\r\n",
        line("p1", START, "e2e4 e7e5", 1200, "opening mate"),
        line("p2", START, "d2d4 d7d5", 1600, "endgame"),
    )
}

fn import(
    source: &Path,
    target: &Path,
    cancel: &Cancel,
    events: &mut Vec<ImportEvent>,
) -> Result<ImportSummary, ImportPuzzlesError> {
    let mut on_event = |event: ImportEvent| events.push(event);
    DuckDbPuzzleImporter::new().import_puzzles(ImportJob {
        source,
        target,
        cancel,
        on_event: &mut on_event,
    })
}

#[test]
fn imports_plain_csv_and_publishes_an_info_ready_database() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("puzzles.csv");
    let target = dir.path().join("puzzles.duckdb");
    let text = sample_csv();
    fs::write(&source, &text).unwrap();
    let mut events = Vec::new();
    let summary = import(&source, &target, &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.puzzles, 2);
    assert_eq!(summary.invalid_lines, 0);
    assert_eq!(summary.bytes_read, text.len() as u64);
    assert!(target.exists());
    assert!(events.iter().any(|event| matches!(
        event,
        ImportEvent::Progress(progress) if progress.puzzles == 2
    )));
    let connection = Connection::open(&target).unwrap();
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM puzzles;", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
    let names: Vec<String> = connection
        .prepare("SELECT name FROM themes ORDER BY name;")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|row| row.unwrap())
        .collect();
    assert_eq!(names, vec!["endgame", "mate", "opening"]);
    assert_eq!(describe_schema::PUZZLE_FORMAT_VERSION, 1);
}

#[test]
fn invalid_lines_are_counted_and_first_ones_reported_in_order() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("mixed.csv");
    let target = dir.path().join("mixed.duckdb");
    let text = format!(
        "{HEADER}\n{}\nbad,line\n{}\n{}\n{}\n{}\n",
        line("ok", START, "e2e4 e7e5", 1200, ""),
        line("fen", "not-a-fen", "e2e4 e7e5", 1300, ""),
        line("few", START, "e2e4", 1400, ""),
        line("illegal", START, "e2e4 e7e4", 1500, ""),
        line("number", START, "e2e4 e7e5", 0, "").replace(",0,", ",high,"),
    );
    fs::write(&source, text).unwrap();
    let mut events = Vec::new();
    let summary = import(&source, &target, &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.puzzles, 1);
    assert_eq!(summary.invalid_lines, 5);
    let invalid: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ImportEvent::InvalidLine(line) => Some((line.line, line.reason)),
            _ => None,
        })
        .collect();
    assert_eq!(
        invalid,
        vec![
            (3, InvalidLineReason::BadLine),
            (4, InvalidLineReason::BrokenFen),
            (5, InvalidLineReason::TooFewMoves),
            (6, InvalidLineReason::IllegalMove),
            (7, InvalidLineReason::BadNumber),
        ]
    );
}

#[test]
fn compressed_bom_quotes_missing_header_and_cut_lines_work() {
    let dir = tempdir().unwrap();
    let plain = dir.path().join("quoted.csv");
    let mut body = Vec::new();
    body.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    body.extend_from_slice(
        format!(
            "\"PuzzleId\",FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags\r\nq1,{START},e2e4 e7e5,1100,50,80,100,\"mate \"\"quoted\"\" weird'json\",https://example.org,opening\r\n"
        )
        .as_bytes(),
    );
    // Truncated record after a complete one.
    body.extend_from_slice(b"cut,FEN,moves,12");
    fs::write(&plain, &body).unwrap();
    let compressed = dir.path().join("quoted.csv.zst");
    let mut encoder =
        zstd::stream::write::Encoder::new(fs::File::create(&compressed).unwrap(), 3).unwrap();
    encoder.write_all(&body).unwrap();
    encoder.finish().unwrap();

    let mut events = Vec::new();
    let target = dir.path().join("zst.duckdb");
    let summary = import(&compressed, &target, &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.puzzles, 1);
    assert_eq!(summary.invalid_lines, 1);
    assert!(events.iter().any(|event| matches!(
        event,
        ImportEvent::InvalidLine(line) if line.line == 3
    )));

    let no_header = dir.path().join("no-header.csv");
    fs::write(
        &no_header,
        format!("{}\n", line("h1", START, "e2e4 e7e5", 1200, "")),
    )
    .unwrap();
    let target2 = dir.path().join("no-header.duckdb");
    let mut events2 = Vec::new();
    let summary2 = import(&no_header, &target2, &Cancel::new(), &mut events2).unwrap();
    assert_eq!(summary2.puzzles, 1);
    assert_eq!(summary2.invalid_lines, 0);
}

#[test]
fn a_list_without_puzzles_leaves_no_database() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("list.csv");
    let target = dir.path().join("list.duckdb");
    for text in ["", HEADER, "White,Black,Result\nAnna,Ben,1-0\n"] {
        fs::write(&source, text).unwrap();
        let result = import(&source, &target, &Cancel::new(), &mut Vec::new());
        assert_eq!(
            result.unwrap_err(),
            ImportPuzzlesError::NoPuzzles(source.clone())
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[test]
fn lists_with_more_or_fewer_unused_columns_are_read() {
    // The first line of the list of Lichess of December 2026.
    let current = "00008,r6k/pp2r2p/4Rp1Q/3p4/8/1N1P2R1/PqP2bPP/7K b - - 0 24,\
        f2g3 e6e7 b2b1 b3c1 b1c1 h6c1,1866,76,95,10675,\
        crushing hangingPiece long middlegame,https://lichess.org/game/787zsVup/black#48,,";
    let row = parse_record(current.as_bytes()).unwrap();
    assert_eq!((row.key.as_str(), row.rating), ("00008", 1866));
    assert_eq!(row.themes.len(), 4);
    let (up_to_themes, _) = current.split_once(",https").unwrap();
    assert_eq!(parse_record(up_to_themes.as_bytes()).unwrap(), row);
    assert_eq!(
        parse_record(format!("{current},,").as_bytes()).unwrap(),
        row
    );
    let (up_to_plays, _) = up_to_themes.rsplit_once(',').unwrap();
    assert!(parse_record(up_to_plays.as_bytes()).is_err());
}

#[test]
fn cancelling_at_each_stage_leaves_no_target_or_temporary_file() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("many.csv");
    let mut text = format!("{HEADER}\n");
    for index in 0..50 {
        text.push_str(&line(&format!("p{index}"), START, "e2e4 e7e5", 1200, ""));
        text.push('\n');
    }
    fs::write(&source, text).unwrap();

    // Cancelled before opening the source.
    let target = dir.path().join("early.duckdb");
    let cancel = Cancel::new();
    cancel.cancel();
    let mut events = Vec::new();
    assert!(matches!(
        import(&source, &target, &cancel, &mut events),
        Err(ImportPuzzlesError::Cancelled)
    ));
    assert!(!target.exists());

    // Cancelled from the first progress event.
    let target = dir.path().join("progress.duckdb");
    let cancel = Cancel::new();
    let mut on_event = |event: ImportEvent| {
        if matches!(event, ImportEvent::Progress(_)) {
            cancel.cancel();
        }
    };
    let result = DuckDbPuzzleImporter::new().import_puzzles(ImportJob {
        source: &source,
        target: &target,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    assert!(matches!(result, Err(ImportPuzzlesError::Cancelled)));
    assert!(!target.exists());
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("progress.duckdb"))
        .collect();
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn existing_target_is_never_overwritten() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("puzzles.csv");
    fs::write(&source, sample_csv()).unwrap();
    let target = dir.path().join("taken.duckdb");
    fs::write(&target, b"old").unwrap();
    let mut events = Vec::new();
    assert!(matches!(
        import(&source, &target, &Cancel::new(), &mut events),
        Err(ImportPuzzlesError::AlreadyExists(_))
    ));
    assert_eq!(fs::read(&target).unwrap(), b"old");
}

#[test]
fn source_and_folder_problems_map_to_typed_errors() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("x.duckdb");
    let mut events = Vec::new();
    let missing = dir.path().join("missing.csv");
    assert!(matches!(
        import(&missing, &target, &Cancel::new(), &mut events),
        Err(ImportPuzzlesError::SourceNotFound(_))
    ));
    let bad_zst = dir.path().join("bad.csv.zst");
    fs::write(&bad_zst, b"not zstd").unwrap();
    assert!(matches!(
        import(&bad_zst, &target, &Cancel::new(), &mut events),
        Err(ImportPuzzlesError::DamagedSource(_))
    ));
    let source = dir.path().join("ok.csv");
    fs::write(&source, sample_csv()).unwrap();
    let missing_folder = dir.path().join("missing").join("x.duckdb");
    assert!(matches!(
        import(&source, &missing_folder, &Cancel::new(), &mut events),
        Err(ImportPuzzlesError::MissingFolder(_))
    ));
    let invalid = dir.path().join("invalid.csv");
    fs::write(&invalid, sample_csv()).unwrap();
    let bad_target = PathBuf::from("/");
    assert!(matches!(
        import(&source, &bad_target, &Cancel::new(), &mut events),
        Err(ImportPuzzlesError::InvalidTarget)
    ));
    let directory_target = dir.path().join("folder");
    fs::create_dir(&directory_target).unwrap();
    assert!(matches!(
        import(&source, &directory_target, &Cancel::new(), &mut events),
        Err(ImportPuzzlesError::AlreadyExists(_))
    ));
}

#[test]
fn csv_field_parser_handles_quotes_commas_newlines_and_errors() {
    assert_eq!(
        parse_fields(b"a,\"b,c\",\"d\"\"e\",\n").unwrap(),
        vec!["a", "b,c", "d\"e", "\n"]
    );
    assert_eq!(parse_fields(b"").unwrap(), vec![""]);
    assert_eq!(parse_fields(b"a,b").unwrap(), vec!["a", "b"]);
    assert!(parse_fields(b"\"unclosed").is_none());
    assert!(parse_fields(b"a\"b").is_none());
    assert!(parse_fields(b"\"a\"x,b").is_none());
}

#[test]
fn record_parser_validates_each_column() {
    let good = line("id", START, "e2e4 e7e5", 1500, "a a b");
    let row = parse_record(good.as_bytes()).unwrap();
    assert_eq!(row.key, "id");
    assert_eq!(row.themes, vec!["a", "b"]);
    assert!(parse_record(b"only,three,fields").is_err());
    let empty_id = line("", START, "e2e4 e7e5", 1500, "");
    assert_eq!(
        parse_record(empty_id.as_bytes()).unwrap_err(),
        InvalidLineReason::BadLine
    );
    let negative_plays = line("id", START, "e2e4 e7e5", 1500, "").replace(",100,", ",-1,");
    assert_eq!(
        parse_record(negative_plays.as_bytes()).unwrap_err(),
        InvalidLineReason::BadNumber
    );
    let huge_rating = line("id", START, "e2e4 e7e5", 1500, "").replace(",1500,", ",99999,");
    assert_eq!(
        parse_record(huge_rating.as_bytes()).unwrap_err(),
        InvalidLineReason::BadNumber
    );
}

#[test]
fn stream_reports_missing_source_and_handles_truncated_quote() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.csv");
    assert!(matches!(
        CsvStream::open(&missing),
        Err(ImportPuzzlesError::SourceNotFound(_))
    ));
    let dir_path = dir.path().join("folder");
    fs::create_dir(&dir_path).unwrap();
    assert!(matches!(
        CsvStream::open(&dir_path),
        Err(ImportPuzzlesError::SourceUnreadable(_))
    ));
    let truncated = dir.path().join("quote.csv");
    fs::write(&truncated, b"\"unclosed").unwrap();
    let mut stream = CsvStream::open(&truncated).unwrap();
    let record = stream.next_record(&Cancel::new()).unwrap().unwrap();
    assert_eq!(record.line, 1);
    assert_eq!(record.bytes, b"\"unclosed");
}

#[test]
fn open_error_mapping_names_read_only_and_disk_full() {
    let target = Path::new("/tmp/x.duckdb");
    assert!(matches!(
        describe_schema::map_open_error(target, &std::io::Error::from_raw_os_error(28)),
        ImportPuzzlesError::DiskFull(_)
    ));
    assert!(matches!(
        describe_schema::map_open_error(target, &std::io::Error::from_raw_os_error(13)),
        ImportPuzzlesError::ReadOnlyFolder(_)
    ));
}

#[test]
fn cancelling_after_the_last_batch_still_leaves_no_target() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("last.csv");
    let target = dir.path().join("last.duckdb");
    fs::write(&source, sample_csv()).unwrap();
    let cancel = Cancel::new();
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.puzzles == 2
        {
            cancel.cancel();
        }
    };
    let result = DuckDbPuzzleImporter::new().import_puzzles(ImportJob {
        source: &source,
        target: &target,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    assert!(matches!(result, Err(ImportPuzzlesError::Cancelled)));
    assert!(!target.exists());
}

#[test]
fn only_the_first_thousand_invalid_lines_are_reported_but_all_are_counted() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("many-invalid.csv");
    let target = dir.path().join("many-invalid.duckdb");
    let mut text = format!("{HEADER}\n");
    for _ in 0..1005 {
        text.push_str("bad,line\n");
    }
    text.push_str(&line("p1", START, "e2e4 e7e5", 1200, "mate"));
    fs::write(&source, text).unwrap();
    let mut events = Vec::new();
    let summary = import(&source, &target, &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.puzzles, 1);
    assert_eq!(summary.invalid_lines, 1005);
    let invalid: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ImportEvent::InvalidLine(line) => Some(line.line),
            _ => None,
        })
        .collect();
    assert_eq!(invalid.len(), 1000);
    assert_eq!(invalid.first().copied(), Some(2));
    assert_eq!(invalid.last().copied(), Some(1001));
}

#[test]
fn a_truncated_zstd_stream_is_a_damaged_source_without_a_target() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("cut.csv.zst");
    let target = dir.path().join("cut.duckdb");
    let mut text = format!("{HEADER}\n");
    for index in 0..200 {
        text.push_str(&line(&format!("p{index}"), START, "e2e4 e7e5", 1200, ""));
        text.push('\n');
    }
    let full = zstd::encode_all(text.as_bytes(), 3).unwrap();
    let cut = &full[..full.len() / 2];
    fs::write(&source, cut).unwrap();
    let mut events = Vec::new();
    let result = import(&source, &target, &Cancel::new(), &mut events);
    assert!(matches!(result, Err(ImportPuzzlesError::DamagedSource(_))));
    assert!(!target.exists());
}

#[test]
fn target_file_publishes_atomically_and_never_replaces() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("fresh.duckdb");
    let file = TargetFile::prepare(&target).unwrap();
    fs::write(file.path(), b"database").unwrap();
    let temp_path = file.path().to_path_buf();
    file.publish().unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"database");
    assert!(!temp_path.exists());

    let existing = dir.path().join("existing.duckdb");
    let file = TargetFile::prepare(&existing).unwrap();
    fs::write(file.path(), b"new").unwrap();
    fs::write(&existing, b"old").unwrap();
    assert!(matches!(
        file.publish(),
        Err(ImportPuzzlesError::AlreadyExists(_))
    ));
    assert_eq!(fs::read(&existing).unwrap(), b"old");

    let dropped_target = dir.path().join("dropped.duckdb");
    {
        let file = TargetFile::prepare(&dropped_target).unwrap();
        fs::write(file.path(), b"partial").unwrap();
    }
    assert!(!dropped_target.exists());
    assert_eq!(
        fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count(),
        0
    );
}

#[test]
fn target_checks_name_parent_and_existing_paths() {
    let dir = tempdir().unwrap();
    assert!(matches!(
        TargetFile::prepare(Path::new("/")),
        Err(ImportPuzzlesError::InvalidTarget)
    ));
    let blocker = dir.path().join("file");
    fs::write(&blocker, b"x").unwrap();
    assert!(matches!(
        TargetFile::prepare(&blocker.join("inside.duckdb")),
        Err(ImportPuzzlesError::MissingFolder(_))
    ));
    let existing = dir.path().join("exists.duckdb");
    fs::write(&existing, b"x").unwrap();
    assert!(matches!(
        TargetFile::prepare(&existing),
        Err(ImportPuzzlesError::AlreadyExists(_))
    ));
    let invalid = dir.path().join("bad\0name.duckdb");
    assert!(matches!(
        TargetFile::prepare(&invalid),
        Err(ImportPuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn more_than_256_distinct_themes_fail_without_publishing() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("themes.csv");
    let target = dir.path().join("themes.duckdb");
    let themes: Vec<String> = (0..257).map(|index| format!("t{index}")).collect();
    let text = format!(
        "{HEADER}\n{}\n",
        line("many", START, "e2e4 e7e5", 1200, &themes.join(" "))
    );
    fs::write(&source, text).unwrap();
    let mut events = Vec::new();
    assert!(matches!(
        import(&source, &target, &Cancel::new(), &mut events),
        Err(ImportPuzzlesError::DatabaseFailed(_))
    ));
    assert!(!target.exists());
}

#[test]
fn a_large_quoted_field_across_chunks_is_read_completely() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("large.csv");
    let target = dir.path().join("large.duckdb");
    let huge_url = "x".repeat(200_000);
    let text = format!(
        "{HEADER}\n{}\n",
        line("big", START, "e2e4 e7e5", 1200, "mate")
            .replace("https://example.org", &format!("\"{huge_url}\""))
    );
    fs::write(&source, text).unwrap();
    let mut events = Vec::new();
    let summary = import(&source, &target, &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.puzzles, 1);
    assert_eq!(summary.invalid_lines, 0);
}

#[test]
fn copy_fallback_and_sync_helpers_report_problems_and_clean_up() {
    let dir = tempdir().unwrap();
    let temp = dir.path().join("temp.duckdb");
    fs::write(&temp, b"new").unwrap();
    let target = dir.path().join("copy.duckdb");
    super::create_target::publish_by_copy(&temp, &target).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"new");
    assert!(matches!(
        super::create_target::publish_by_copy(&temp, &target),
        Err(ImportPuzzlesError::AlreadyExists(_))
    ));
    assert_eq!(fs::read(&target).unwrap(), b"new");
    let missing = dir.path().join("missing.duckdb");
    assert!(super::create_target::publish_by_copy(&dir.path().join("nope"), &missing).is_err());
    let failed = dir.path().join("failed.duckdb");
    assert!(super::create_target::publish_by_copy(dir.path(), &failed).is_err());
    assert!(!failed.exists());
    assert!(super::create_target::sync_directory(dir.path()).is_ok());
    assert!(
        super::create_target::sync_directory(&dir.path().join("missing").join("file")).is_err()
    );
    let long_parent = dir.path().join("x".repeat(300));
    assert!(super::create_target::publish_by_copy(&temp, &long_parent.join("t.duckdb")).is_err());
    let file = dir.path().join("not_a_dir.duckdb");
    fs::write(&file, b"x").unwrap();
    assert!(super::create_target::publish_by_copy(&temp, &file.join("child.duckdb")).is_err());
}

#[test]
fn a_vanished_temporary_file_reports_a_publish_failure() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("vanished.duckdb");
    let file = TargetFile::prepare(&target).unwrap();
    fs::write(file.path(), b"data").unwrap();
    fs::remove_file(file.path()).unwrap();
    assert!(file.publish().is_err());
    assert!(!target.exists());
}

#[test]
fn schema_error_mapping_distinguishes_open_failures() {
    let target = Path::new("/tmp/x.duckdb");
    assert!(matches!(
        describe_schema::map_open_error(target, &std::io::Error::from_raw_os_error(2)),
        ImportPuzzlesError::MissingFolder(_)
    ));
    let error = duckdb::Error::InvalidPath(PathBuf::from("plain"));
    assert!(matches!(
        describe_schema::map_database(target, &error),
        ImportPuzzlesError::DatabaseFailed(_)
    ));
}

#[test]
fn csv_stream_waits_for_a_quote_split_across_the_chunk_boundary() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("boundary.csv");
    let mut bytes = Vec::new();
    bytes.push(b'"');
    bytes.extend(std::iter::repeat_n(b'a', 65534));
    bytes.push(b'"');
    bytes.extend_from_slice(b",tail,second\n");
    fs::write(&path, &bytes).unwrap();
    let mut stream = CsvStream::open(&path).unwrap();
    let record = stream.next_record(&Cancel::new()).unwrap().unwrap();
    assert_eq!(record.bytes.len(), 65548);
    let fields = parse_fields(&record.bytes).unwrap();
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0].len(), 65534);
    assert_eq!(fields[1], "tail");
    assert_eq!(fields[2], "second");
}

#[test]
fn csv_stream_reads_many_lines_across_chunks_and_compacts() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("many.csv");
    let mut text = String::new();
    for _ in 0..20_000 {
        text.push_str("abcdefghij\n");
    }
    fs::write(&path, text).unwrap();
    let mut stream = CsvStream::open(&path).unwrap();
    let mut count = 0_u64;
    while let Some(record) = stream.next_record(&Cancel::new()).unwrap() {
        count += 1;
        assert_eq!(record.line, count);
        assert_eq!(record.bytes, b"abcdefghij");
    }
    assert_eq!(count, 20_000);
}

#[test]
fn parser_helpers_cover_cancellation_bad_numbers_and_broken_positions() {
    let cancel = Cancel::new();
    cancel.cancel();
    let record = RawCsvRecord {
        line: 1,
        bytes: line("id", START, "e2e4 e7e5", 1200, "").into_bytes(),
    };
    assert!(matches!(
        super::parse_batch::parse_batch(&[record], &cancel),
        Err(ImportPuzzlesError::Cancelled)
    ));
    let record = RawCsvRecord {
        line: 1,
        bytes: line("id", START, "e2e4 e7e5", 1200, "").into_bytes(),
    };
    assert!(matches!(
        super::parse_batch::parse_chunk(&[record], &cancel),
        Err(ImportPuzzlesError::Cancelled)
    ));
    let records: Vec<RawCsvRecord> = (0..20)
        .map(|index| RawCsvRecord {
            line: index + 1,
            bytes: line("id", START, "e2e4 e7e5", 1200, "").into_bytes(),
        })
        .collect();
    assert!(matches!(
        super::parse_batch::parse_parallel(&records, 4, &cancel),
        Err(ImportPuzzlesError::Cancelled)
    ));

    let bad_popularity = line("id", START, "e2e4 e7e5", 1200, "").replace(",80,", ",x,");
    assert_eq!(
        parse_record(bad_popularity.as_bytes()).unwrap_err(),
        InvalidLineReason::BadNumber
    );
    let bad_position = line("id", "8/8/8/8/8/8/8/8 w - - 0 1", "e2e4 e7e5", 1200, "");
    assert_eq!(
        parse_record(bad_position.as_bytes()).unwrap_err(),
        InvalidLineReason::BrokenFen
    );
    let bad_move = line("id", START, "e2e4 e7e7", 1200, "");
    assert_eq!(
        parse_record(bad_move.as_bytes()).unwrap_err(),
        InvalidLineReason::IllegalMove
    );
}

#[test]
fn csv_reader_covers_cancellation_eof_quotes_and_unreadable_paths() {
    let dir = tempdir().unwrap();
    let quoted = dir.path().join("quoted-eof.csv");
    fs::write(&quoted, b"\"abcdef\"").unwrap();
    let mut stream = CsvStream::open(&quoted).unwrap();
    let record = stream.next_record(&Cancel::new()).unwrap().unwrap();
    assert_eq!(record.bytes, b"\"abcdef\"");
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(
        stream.next_record(&cancel),
        Err(ImportPuzzlesError::Cancelled)
    ));
    assert!(matches!(
        CsvStream::open(Path::new("bad\0path")),
        Err(ImportPuzzlesError::SourceUnreadable(_))
    ));
    let mem = CsvStream::open(Path::new("/proc/self/mem"));
    if let Ok(mut stream) = mem {
        assert!(stream.next_record(&Cancel::new()).is_err());
    }
}

#[test]
fn writer_reports_cancellation_and_writes_empty_batches_safely() {
    let dir = tempdir().unwrap();
    let connection = duckdb::Connection::open_in_memory().unwrap();
    let path = dir.path().join("writer.duckdb");
    describe_schema::create_schema(&connection, &path).unwrap();
    let mut writer = super::write_puzzles::PuzzleWriter::new(&connection, &path);
    assert_eq!(writer.write_rows(&[], &Cancel::new()), Ok(()));
    let row = parse_record(line("id", START, "e2e4 e7e5", 1200, "mate mate").as_bytes()).unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        writer.write_rows(std::slice::from_ref(&row), &cancel),
        Err(ImportPuzzlesError::Cancelled)
    );
    writer.write_rows(&[row], &Cancel::new()).unwrap();
    writer.finish().unwrap();
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM puzzles;", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn schema_message_mapping_and_helpers_cover_error_kinds() {
    let path = Path::new("/tmp/x.duckdb");
    assert!(matches!(
        describe_schema::map_database_message(path, "No space left on device"),
        ImportPuzzlesError::DiskFull(_)
    ));
    assert!(matches!(
        describe_schema::map_database_message(path, "Permission denied"),
        ImportPuzzlesError::ReadOnlyFolder(_)
    ));
    assert!(matches!(
        describe_schema::map_database_message(path, "Could not set lock on file"),
        ImportPuzzlesError::DatabaseFailed(_)
    ));
    let io_error: std::io::Result<()> = Err(std::io::Error::other("io"));
    assert!(matches!(
        io_error.or_io_error(path),
        Err(ImportPuzzlesError::DatabaseFailed(_))
    ));
    let db_error: duckdb::Result<()> = Err(duckdb::Error::InvalidQuery);
    assert!(db_error.or_database_error(path).is_err());
    let directory = tempdir().unwrap();
    assert!(matches!(
        TargetFile::prepare(&directory.path().join("bad\0dir").join("db.duckdb")),
        Err(ImportPuzzlesError::MissingFolder(_) | ImportPuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn full_batches_flush_in_the_middle_and_cancel_after_a_progress_event() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("large.csv");
    let target = dir.path().join("large.duckdb");
    let mut text = format!("{HEADER}\n");
    for index in 0..4100 {
        text.push_str(&line(&format!("p{index}"), START, "e2e4 e7e5", 1200, ""));
        text.push('\n');
    }
    fs::write(&source, text).unwrap();
    let cancel = Cancel::new();
    let mut saw_progress = false;
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event {
            saw_progress = true;
            if progress.puzzles >= 4096 {
                cancel.cancel();
            }
        }
    };
    let result = DuckDbPuzzleImporter::new().import_puzzles(ImportJob {
        source: &source,
        target: &target,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    assert!(saw_progress);
    assert!(matches!(result, Err(ImportPuzzlesError::Cancelled)));
    assert!(!target.exists());

    let cancel = Cancel::new();
    let mut events = Vec::new();
    let summary = import(&source, &target, &cancel, &mut events).unwrap();
    assert_eq!(summary.puzzles, 4100);
}

#[test]
fn malformed_fields_and_corrupt_zstd_files_are_rejected() {
    assert!(parse_fields(b"\"a\"x").is_none());
    assert!(parse_fields(b"a\"b").is_none());
    let dir = tempdir().unwrap();
    let damaged = dir.path().join("damaged.csv.zst");
    fs::write(&damaged, b"not zstd").unwrap();
    let result = CsvStream::open(&damaged);
    match result {
        Ok(mut stream) => {
            assert!(stream.next_record(&Cancel::new()).is_err());
        }
        Err(error) => assert!(matches!(error, ImportPuzzlesError::DamagedSource(_))),
    }
}

#[test]
fn copy_publish_paths_and_target_errors_are_covered() {
    let dir = tempdir().unwrap();
    let temp = dir.path().join("temp.duckdb");
    let target = dir.path().join("target.duckdb");
    fs::write(&temp, b"payload").unwrap();
    super::create_target::publish_by_copy(&temp, &target).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"payload");
    assert_eq!(
        super::create_target::publish_by_copy(&temp, &target),
        Err(ImportPuzzlesError::AlreadyExists(target.clone()))
    );
    let source = dir.path().join("source.duckdb");
    fs::write(&source, b"abcdef").unwrap();
    let mut from = fs::File::open(&source).unwrap();
    let mut to = fs::File::create(dir.path().join("copy.duckdb")).unwrap();
    super::create_target::copy_and_sync(&mut from, &mut to).unwrap();
    assert!(matches!(
        TargetFile::prepare(Path::new("/proc/kingfisher-puzzle.duckdb")),
        Err(ImportPuzzlesError::MissingFolder(_))
    ));
}
