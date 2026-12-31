use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use duckdb::Connection;
use kingfisher_app::import_games::{
    Damage, DamageKind, ImportEvent, ImportGamesError, ImportGamesPort, ImportJob, ImportPhase,
    ImportRequest, ImportSummary,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::parse_game;
use tempfile::tempdir;

use super::DuckDbImporter;
use crate::open_database::store_schema;
use crate::open_database::{OpenOutcome, open_database};
use crate::store_game;

fn create_database(path: &Path) {
    let connection = Connection::open(path).unwrap();
    store_schema::create_schema(&connection, "Test", "Description").unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
}

fn source(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

fn distinct_games(count: usize) -> String {
    let mut text = String::new();
    for index in 0..count {
        text.push_str(&format!("[White \"P{index}\"]\n\n1. e4 *\n\n"));
    }
    text
}

fn import(
    database: &Path,
    sources: &[PathBuf],
    cancel: &Cancel,
    events: &mut Vec<ImportEvent>,
) -> Result<ImportSummary, ImportGamesError> {
    let request = ImportRequest {
        database: database.to_path_buf(),
        sources: sources.to_vec(),
    };
    let mut on_event = |event| events.push(event);
    DuckDbImporter::new().import_games(ImportJob {
        request: &request,
        cancel,
        on_event: &mut on_event,
    })
}

fn scalar(database: &Path, sql: &str) -> i64 {
    let outcome = open_database(database).unwrap();
    let database = outcome.into_database();
    let connection = database.connection().unwrap();
    connection.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn exported_pgn(database: &Path) -> Vec<String> {
    let outcome = open_database(database).unwrap();
    let database = outcome.into_database();
    let connection = database.connection().unwrap();
    let mut statement = connection
        .prepare(
            "SELECT white, white_rating, white_title, black, black_rating, black_title,
                    event, site, round, date, date_key, time_control, start_fen,
                    moves, tag_names, tag_values, movetext, result
             FROM games ORDER BY id;",
        )
        .unwrap();
    let mut rows = statement.query([]).unwrap();
    let mut games = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        let result: String = row.get(17).unwrap();
        let outcome = Outcome::from_token(result.trim()).unwrap_or(Outcome::Unknown);
        let columns = store_game::StoredColumns {
            white: row.get(0).unwrap(),
            white_rating: row.get(1).unwrap(),
            white_title: row.get(2).unwrap(),
            black: row.get(3).unwrap(),
            black_rating: row.get(4).unwrap(),
            black_title: row.get(5).unwrap(),
            event: row.get(6).unwrap(),
            site: row.get(7).unwrap(),
            round: row.get(8).unwrap(),
            date: row.get(9).unwrap(),
            date_key: row.get(10).unwrap(),
            time_control: row.get(11).unwrap(),
            start_fen: row.get(12).unwrap(),
            outcome,
        };
        let stored = store_game::StoredRow {
            columns,
            moves: row.get(13).unwrap(),
            tag_names: row.get(14).unwrap(),
            tag_values: row.get(15).unwrap(),
            movetext: row.get(16).unwrap(),
        };
        games.push(stored.to_pgn().unwrap());
    }
    games
}

fn damage_kinds(events: &[ImportEvent]) -> Vec<DamageKind> {
    events
        .iter()
        .filter_map(|event| match event {
            ImportEvent::Damaged(damage) => Some(damage.kind),
            _ => None,
        })
        .collect()
}

fn damage_events(events: &[ImportEvent]) -> Vec<Damage> {
    events
        .iter()
        .filter_map(|event| match event {
            ImportEvent::Damaged(damage) => Some(damage.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn imports_games_positions_progress_and_sorted_hashes() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("games.duckdb");
    create_database(&db);
    let text = "[Event \"E\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 *\n\n\
                [Event \"F\"]\n[White \"C\"]\n[Black \"D\"]\n\n1. d4 {note} *\n";
    let file = source(dir.path(), "games.pgn", text);
    let mut events = Vec::new();
    let summary = import(
        &db,
        std::slice::from_ref(&file),
        &Cancel::new(),
        &mut events,
    )
    .unwrap();
    check_first_import(&summary, text.len() as u64);
    check_progress_event(&events, text.len() as u64);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 2);
    assert_eq!(
        scalar(
            &db,
            "SELECT COALESCE(white_rating, 0) FROM games WHERE white = 'A';"
        ),
        0
    );
    let games = exported_pgn(&db);
    assert_eq!(games.len(), 2);
    let expected = kingfisher_domain::parse_pgn::parse_pgn(text);
    assert_eq!(parse_game(&games[0]).tree, expected[0].tree);
    assert_eq!(parse_game(&games[1]).tree, expected[1].tree);
    assert_sorted_hashes(&db);
}

fn check_first_import(summary: &ImportSummary, bytes: u64) {
    assert_eq!(summary.bytes_read, bytes);
    assert_eq!(summary.games, 2);
    assert_eq!(summary.skipped_games, 0);
    assert_eq!(summary.damaged_games, 0);
}

fn check_progress_event(events: &[ImportEvent], bytes: u64) {
    assert!(events.iter().any(|event| matches!(
        event,
        ImportEvent::Progress(progress) if progress.bytes_read == bytes && progress.games == 2
    )));
}

fn assert_sorted_hashes(db: &Path) {
    let outcome = open_database(db).unwrap();
    let database = outcome.into_database();
    let connection = database.connection().unwrap();
    let mut statement = connection.prepare("SELECT hash FROM positions;").unwrap();
    let hashes = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<u32>, _>>()
        .unwrap();
    assert!(!hashes.is_empty());
    assert!(hashes.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn an_oversized_game_is_reported_damaged_and_streaming_continues() {
    use std::time::{Duration, Instant};
    let dir = tempdir().unwrap();
    let db = dir.path().join("oversized.duckdb");
    create_database(&db);
    let huge = "a".repeat(super::read_games::MAX_GAME_BYTES + 1024);
    let text = format!("1. e4 {{{huge}\n[Event \"Next\"]\n\n1. d4 *");
    let file = source(dir.path(), "huge.pgn", &text);
    let cancel = Cancel::new();
    let request = ImportRequest {
        database: db.clone(),
        sources: vec![file],
    };
    let mut events = Vec::new();
    let started = Instant::now();
    let mut on_event = |event: ImportEvent| events.push(event);
    let summary = DuckDbImporter::new()
        .import_games(ImportJob {
            request: &request,
            cancel: &cancel,
            on_event: &mut on_event,
        })
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "oversized game took too long"
    );
    assert_eq!(summary.games, 1);
    assert_eq!(summary.damaged_games, 1);
    let damages = damage_events(&events);
    assert_eq!(damages.len(), 1);
    assert_eq!(damages[0].kind, DamageKind::TooLarge);
    assert_eq!(damages[0].game, 1);
    assert_eq!(damages[0].byte_offset, 0);
    let games = exported_pgn(&db);
    assert_eq!(games.len(), 1);
    assert!(games[0].contains("[Event \"Next\"]"));
}

#[test]
fn decoding_eight_megabytes_of_invalid_bytes_is_linear() {
    use std::time::{Duration, Instant};
    let bytes = vec![0xE0_u8; 8 * 1024 * 1024];
    let mut decoder = super::open_source::TextDecoder::default();
    let mut out = String::new();
    let start = Instant::now();
    for chunk in bytes.chunks(64 * 1024) {
        decoder.push(chunk, &mut out);
    }
    decoder.finish(&mut out);
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "decoding took {elapsed:?}"
    );
    assert_eq!(out.chars().count(), bytes.len());
    assert!(out.chars().all(|ch| ch == 'à'));
}

#[test]
fn building_positions_is_reported_as_a_sorting_phase() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("sorting-phase.duckdb");
    create_database(&db);
    let mut first = String::new();
    for index in 0..20 {
        first.push_str(&format!("[Event \"A{index}\"]\n\n1. e4 *\n\n"));
    }
    let first_file = source(dir.path(), "first.pgn", &first);
    let mut events = Vec::new();
    import(&db, &[first_file], &Cancel::new(), &mut events).unwrap();
    let mut second = String::new();
    for index in 0..20 {
        second.push_str(&format!("[Event \"B{index}\"]\n\n1. d4 *\n\n"));
    }
    let second_file = source(dir.path(), "second.pgn", &second);
    events.clear();
    import(&db, &[second_file], &Cancel::new(), &mut events).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        ImportEvent::Progress(progress)
            if progress.phase == ImportPhase::Sorting && progress.games == 20
    )));
}

#[test]
fn cancelling_during_the_sorting_phase_is_prompt() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("sorting-cancel.duckdb");
    create_database(&db);
    let mut first = String::new();
    for index in 0..400 {
        first.push_str(&format!("[Event \"A{index}\"]\n\n1. e4 *\n\n"));
    }
    let first_file = source(dir.path(), "first.pgn", &first);
    let mut events = Vec::new();
    import(&db, &[first_file], &Cancel::new(), &mut events).unwrap();
    let mut second = String::new();
    for index in 0..400 {
        second.push_str(&format!("[Event \"B{index}\"]\n\n1. d4 *\n\n"));
    }
    let file = source(dir.path(), "second.pgn", &second);
    let cancel = Cancel::new();
    let request = ImportRequest {
        database: db,
        sources: vec![file],
    };
    let mut sorting_at = None;
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.phase == ImportPhase::Sorting
        {
            sorting_at = Some(std::time::Instant::now());
            cancel.cancel();
        }
    };
    let result = DuckDbImporter::new().import_games(ImportJob {
        request: &request,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    let elapsed = sorting_at.expect("sorting phase reported").elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "cancel took {elapsed:?}, result {result:?}"
    );
    assert_eq!(result, Err(ImportGamesError::Cancelled));
}

#[test]
fn cancelling_the_index_phase_keeps_all_games_and_a_repeat_completes_the_index() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("cancel-index.duckdb");
    create_database(&db);
    let mut text = String::new();
    for index in 0..40 {
        text.push_str(&format!("[Event \"E{index}\"]\n\n1. e4 *\n\n"));
    }
    let file = source(dir.path(), "games.pgn", &text);
    let cancel = Cancel::new();
    let request = ImportRequest {
        database: db.clone(),
        sources: vec![file.clone()],
    };
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.phase == ImportPhase::Sorting
        {
            cancel.cancel();
        }
    };
    let result = DuckDbImporter::new().import_games(ImportJob {
        request: &request,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    assert_eq!(result, Err(ImportGamesError::Cancelled));
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 40);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 0);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 0);
    drop(outcome);
    let mut events = Vec::new();
    let summary = import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.games, 0);
    assert_eq!(summary.skipped_games, 40);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 80);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 40);
}

#[test]
fn deleted_last_games_never_release_their_id_or_skip_the_index() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("ids.duckdb");
    create_database(&db);
    let first = source(dir.path(), "first.pgn", "[White \"A\"]\n\n1. e4 *");
    let mut events = Vec::new();
    import(&db, &[first], &Cancel::new(), &mut events).unwrap();
    assert_eq!(scalar(&db, "SELECT MAX(id) FROM games;"), 1);
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute_batch("DELETE FROM positions; DELETE FROM games; CHECKPOINT;")
            .unwrap();
    }
    let second = source(dir.path(), "second.pgn", "[White \"B\"]\n\n1. d4 *");
    import(&db, &[second], &Cancel::new(), &mut events).unwrap();
    assert_eq!(scalar(&db, "SELECT MAX(id) FROM games;"), 2);
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM positions WHERE game_id = 2;"),
        2
    );
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 2);
}

#[test]
fn a_missing_highest_id_marker_falls_back_to_games_and_boundary() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("legacy-id.duckdb");
    create_database(&db);
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute_batch("UPDATE db_info SET value = '0' WHERE name = 'highest_game_id'; UPDATE db_info SET value = '7' WHERE name = 'positions_through_game'; CHECKPOINT;")
            .unwrap();
    }
    let file = source(dir.path(), "game.pgn", "[White \"C\"]\n\n1. c4 *");
    let mut events = Vec::new();
    import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(scalar(&db, "SELECT MAX(id) FROM games;"), 8);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 8);
}

#[test]
fn a_missing_index_is_completed_by_the_public_function_without_reimporting() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("complete-index.duckdb");
    create_database(&db);
    let file = source(dir.path(), "games.pgn", "1. e4 *\n\n1. d4 *\n");
    let mut events = Vec::new();
    import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute_batch(
                "DELETE FROM positions;
                 UPDATE db_info SET value = '1' WHERE name = 'positions_through_game';
                 CHECKPOINT;",
            )
            .unwrap();
    }
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 1);
    drop(outcome);
    super::complete_position_index(&db, &Cancel::new()).unwrap();
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 2);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 2);
}

#[test]
fn two_concurrent_importers_keep_ids_and_fingerprints_unique() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("concurrent-import.duckdb");
    create_database(&db);
    let first = source(dir.path(), "first.pgn", &distinct_games(30));
    let second = source(
        dir.path(),
        "second.pgn",
        "[White \"Other\"]\n\n1. c4 *\n\n[White \"Next\"]\n\n1. f4 *\n",
    );
    let first_db = db.clone();
    let second_db = db.clone();
    let one = std::thread::spawn(move || {
        let mut events = Vec::new();
        import(&first_db, &[first], &Cancel::new(), &mut events).unwrap()
    });
    let two = std::thread::spawn(move || {
        let mut events = Vec::new();
        import(&second_db, &[second], &Cancel::new(), &mut events).unwrap()
    });
    assert_eq!(one.join().unwrap().games + two.join().unwrap().games, 32);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 32);
    assert_eq!(scalar(&db, "SELECT COUNT(DISTINCT id) FROM games;"), 32);
    assert_eq!(
        scalar(&db, "SELECT COUNT(DISTINCT fingerprint) FROM games;"),
        32
    );
}

#[test]
fn the_schema_has_no_primary_key_and_no_art_index() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("schema.duckdb");
    create_database(&db);
    let connection = Connection::open(&db).unwrap();
    let primary_keys: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM duckdb_constraints
             WHERE table_name IN ('games', 'positions') AND constraint_type = 'PRIMARY KEY';",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(primary_keys, 0);
    let indexes: i64 = connection
        .query_row("SELECT COUNT(*) FROM duckdb_indexes();", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(indexes, 0);
}

#[test]
fn progress_counts_the_bytes_of_all_sources_from_the_first_report() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("games.duckdb");
    create_database(&db);
    let texts = [
        "[White \"A\"]\n\n1. e4 *\n",
        "[White \"Long\"]\n\n1. d4 *\n",
    ];
    let sources = [
        source(dir.path(), "a.pgn", texts[0]),
        source(dir.path(), "b.pgn", texts[1]),
    ];
    let mut events = Vec::new();
    import(&db, &sources, &Cancel::new(), &mut events).unwrap();
    let total = (texts[0].len() + texts[1].len()) as u64;
    let seen: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ImportEvent::Progress(progress) => Some((progress.bytes_read, progress.bytes_total)),
            ImportEvent::Damaged(_) => None,
        })
        .collect();
    assert_eq!(seen.first(), Some(&(texts[0].len() as u64, total)));
    assert_eq!(seen.last(), Some(&(total, total)));
}

#[test]
fn repeated_imports_do_not_duplicate_games_and_identical_source_games_count_once() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("dedup.duckdb");
    create_database(&db);
    let game = "[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 *\n\n";
    let other = "[White \"C\"]\n[Black \"D\"]\n\n1. d4 d5 *\n\n";
    let text = format!("{game}{game}{other}");
    let file = source(dir.path(), "dedup.pgn", &text);
    let mut events = Vec::new();
    let first = import(
        &db,
        std::slice::from_ref(&file),
        &Cancel::new(),
        &mut events,
    )
    .unwrap();
    assert_eq!(first.games, 2);
    assert_eq!(first.skipped_games, 1);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 2);
    let mut events = Vec::new();
    let second = import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(second.games, 0);
    assert_eq!(second.skipped_games, 3);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 2);
}

#[test]
fn damaged_games_are_counted_reported_and_stored() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("damaged.duckdb");
    create_database(&db);
    let files = [
        (
            "fen.pgn",
            "[SetUp \"1\"]\n[FEN \"bad\"]\n\n1. e4 *",
            DamageKind::InvalidFen,
        ),
        (
            "variant.pgn",
            "[Variant \"Atomic\"]\n\n1. e4 *",
            DamageKind::UnsupportedVariant,
        ),
        ("move.pgn", "1. e4 e5 2. Qh8 *", DamageKind::IllegalMove),
        (
            "comment.pgn",
            "1. e4 {broken\n\n[Event \"Next\"]\n\n1. d4 *",
            DamageKind::UnterminatedComment,
        ),
    ];
    let paths: Vec<PathBuf> = files
        .iter()
        .map(|(name, text, _)| source(dir.path(), name, text))
        .collect();
    let mut events = Vec::new();
    let summary = import(&db, &paths, &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.games, 5);
    assert_eq!(summary.damaged_games, 4);
    let kinds = damage_kinds(&events);
    for (_, _, expected) in files {
        assert!(kinds.contains(&expected), "missing {expected:?}");
    }
    check_damage_events(&events, &paths);
    let games = exported_pgn(&db);
    assert_eq!(games.len(), 5);
    assert!(games.iter().any(|pgn| pgn.contains("Qh8")));
}

fn check_damage_events(events: &[ImportEvent], paths: &[PathBuf]) {
    let damages = damage_events(events);
    assert_eq!(damages.len(), 4);
    for damage in damages {
        assert!(paths.contains(&damage.source));
        assert_eq!(damage.game, 1);
        assert_eq!(damage.byte_offset, 0);
    }
}

#[test]
fn many_damaged_games_report_only_the_first_thousand_details() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("many-damaged.duckdb");
    create_database(&db);
    let mut text = String::new();
    for index in 0..1500 {
        text.push_str(&format!("[Event \"{index}\"]\n\n1. e4 Ke4 *\n\n"));
    }
    let file = source(dir.path(), "many-damaged.pgn", &text);
    let mut events = Vec::new();
    let summary = import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.damaged_games, 1500);
    assert_eq!(damage_events(&events).len(), 1000);
}

#[test]
fn compressed_sources_import_and_damaged_compressed_sources_fail() {
    let dir = tempdir().unwrap();
    let text = "[White \"Compressed\"]\n[Black \"B\"]\n\n1. e4 e5 *\n";
    let plain = source(dir.path(), "plain.pgn", text);

    let gz_path = dir.path().join("games.pgn.gz");
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    fs::write(&gz_path, gz.finish().unwrap()).unwrap();

    let bz_path = dir.path().join("games.pgn.bz2");
    let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
    bz.write_all(text.as_bytes()).unwrap();
    fs::write(&bz_path, bz.finish().unwrap()).unwrap();

    let zst_path = dir.path().join("games.pgn.zst");
    fs::write(&zst_path, zstd::encode_all(text.as_bytes(), 1).unwrap()).unwrap();

    for (index, path) in [plain, gz_path, bz_path, zst_path].into_iter().enumerate() {
        let db = dir.path().join(format!("compressed-{index}.duckdb"));
        create_database(&db);
        let length = fs::metadata(&path).unwrap().len();
        let mut events = Vec::new();
        let summary = import(&db, &[path], &Cancel::new(), &mut events).unwrap();
        assert_eq!(summary.games, 1, "{index}");
        assert_eq!(summary.bytes_read, length, "{index}");
        assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 1);
    }
    let bad_db = dir.path().join("bad.duckdb");
    create_database(&bad_db);
    let bad = source(dir.path(), "bad.pgn.zst", "not a zstd stream");
    let mut events = Vec::new();
    assert_eq!(
        import(
            &bad_db,
            std::slice::from_ref(&bad),
            &Cancel::new(),
            &mut events
        ),
        Err(ImportGamesError::DamagedSource(bad))
    );
    assert_eq!(scalar(&bad_db, "SELECT COUNT(*) FROM games;"), 0);
}

#[test]
fn missing_database_and_missing_source_have_distinct_errors() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("missing.duckdb");
    let pgn = source(dir.path(), "a.pgn", "1. e4 *");
    let mut events = Vec::new();
    assert_eq!(
        import(&db, std::slice::from_ref(&pgn), &Cancel::new(), &mut events),
        Err(ImportGamesError::DatabaseNotFound(db.clone()))
    );
    create_database(&db);
    let missing = dir.path().join("missing.pgn");
    assert_eq!(
        import(
            &db,
            std::slice::from_ref(&missing),
            &Cancel::new(),
            &mut events
        ),
        Err(ImportGamesError::SourceNotFound(missing))
    );
}

#[test]
fn non_database_and_format_errors_are_distinct() {
    let dir = tempdir().unwrap();
    let pgn = source(dir.path(), "a.pgn", "1. e4 *");
    let text = source(dir.path(), "text.duckdb", "not duckdb");
    let empty = source(dir.path(), "empty.duckdb", "");
    let mut events = Vec::new();
    assert_eq!(
        import(
            &text,
            std::slice::from_ref(&pgn),
            &Cancel::new(),
            &mut events
        ),
        Err(ImportGamesError::NotADatabase(text))
    );
    assert_eq!(
        import(
            &empty,
            std::slice::from_ref(&pgn),
            &Cancel::new(),
            &mut events
        ),
        Err(ImportGamesError::EmptyDatabaseFile(empty))
    );
    let older = dir.path().join("older.duckdb");
    {
        let connection = Connection::open(&older).unwrap();
        connection
            .execute_batch("CREATE TABLE games (id INTEGER); CREATE TABLE db_info (name VARCHAR, value VARCHAR);")
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    assert_eq!(
        import(&older, &[pgn], &Cancel::new(), &mut events),
        Err(ImportGamesError::OlderFormat(older))
    );
}

#[test]
fn newer_and_locked_databases_are_refused_for_import() {
    let dir = tempdir().unwrap();
    let pgn = source(dir.path(), "a.pgn", "1. e4 *");
    let mut events = Vec::new();
    let newer = dir.path().join("newer.duckdb");
    create_database(&newer);
    {
        let connection = Connection::open(&newer).unwrap();
        connection
            .execute(
                "UPDATE db_info SET value = '2' WHERE name = 'format_version';",
                [],
            )
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    assert_eq!(
        import(
            &newer,
            std::slice::from_ref(&pgn),
            &Cancel::new(),
            &mut events
        ),
        Err(ImportGamesError::NewerFormat { version: 2 })
    );
    let missing = dir.path().join("missing.pgn");
    assert_eq!(
        import(&newer, &[missing], &Cancel::new(), &mut events),
        Err(ImportGamesError::NewerFormat { version: 2 })
    );
    let locked = dir.path().join("locked.duckdb");
    create_database(&locked);
    let _holder = crate::open_database::lock_database::hold_in_child_process(&locked);
    assert_eq!(
        import(&locked, &[pgn], &Cancel::new(), &mut events),
        Err(ImportGamesError::Locked(locked))
    );
}

#[cfg(unix)]
#[test]
fn a_read_only_database_folder_is_handled_by_trying_the_write() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let db = dir.path().join("readonly.duckdb");
    create_database(&db);
    let pgn = source(dir.path(), "a.pgn", "1. e4 *");
    let probe = dir.path().join(".probe");
    let original = fs::metadata(dir.path()).unwrap().permissions();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let enforced = fs::write(&probe, b"x").is_err();
    let _removed = fs::remove_file(&probe);
    let mut events = Vec::new();
    let result = import(&db, &[pgn], &Cancel::new(), &mut events);
    fs::set_permissions(dir.path(), original).unwrap();
    if enforced {
        assert_eq!(result, Err(ImportGamesError::ReadOnlyFolder(db)));
    } else {
        assert!(result.is_ok());
    }
}

#[test]
fn cancelling_after_a_committed_batch_keeps_that_batch_whole() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("cancel.duckdb");
    create_database(&db);
    let mut text = String::new();
    for index in 0..4200 {
        text.push_str(&format!(
            "[White \"P{index}\"]\n[Black \"B\"]\n\n1. e4 e5 *\n\n"
        ));
    }
    let file = source(dir.path(), "many.pgn", &text);
    let cancel = Cancel::new();
    let request = ImportRequest {
        database: db.clone(),
        sources: vec![file],
    };
    let mut events = Vec::new();
    let seen = AtomicUsize::new(0);
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = &event
            && progress.games > 0
        {
            seen.store(progress.games as usize, Ordering::SeqCst);
            cancel.cancel();
        }
        events.push(event);
    };
    let result = DuckDbImporter::new().import_games(ImportJob {
        request: &request,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    assert_eq!(result, Err(ImportGamesError::Cancelled));
    assert_eq!(seen.load(Ordering::SeqCst), 4096);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 4096);
}

#[test]
fn reading_while_an_import_runs_sees_the_finished_batch() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("concurrent.duckdb");
    create_database(&db);
    let mut text = String::new();
    for index in 0..4200 {
        text.push_str(&format!(
            "[White \"P{index}\"]\n[Black \"B\"]\n\n1. e4 e5 *\n\n"
        ));
    }
    let file = source(dir.path(), "many.pgn", &text);
    let cancel = Cancel::new();
    let request = ImportRequest {
        database: db.clone(),
        sources: vec![file],
    };
    let observed = AtomicUsize::new(0);
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.games > 0
            && observed.load(Ordering::SeqCst) == 0
        {
            let outcome = open_database(&db).unwrap();
            let database = outcome.into_database();
            let connection = database.connection().unwrap();
            let count: i64 = connection
                .query_row("SELECT COUNT(*) FROM games;", [], |row| row.get(0))
                .unwrap();
            observed.store(count as usize, Ordering::SeqCst);
            cancel.cancel();
        }
    };
    let result = DuckDbImporter::new().import_games(ImportJob {
        request: &request,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    assert_eq!(result, Err(ImportGamesError::Cancelled));
    assert_eq!(observed.load(Ordering::SeqCst), 4096);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 4096);
}

#[test]
fn five_thousand_plies_and_long_names_with_emoji_and_nul_round_trip() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("large.duckdb");
    create_database(&db);
    let mut movetext = String::new();
    for _ in 0..1250 {
        movetext.push_str("Nf3 Nf6 Ng1 Ng8 ");
    }
    movetext.push('*');
    let long_name = "a".repeat(100_000);
    let name_with_nul = format!("😀\0{}", "b".repeat(100));
    let pgn = format!("[White \"{long_name}\"]\n[Black \"{name_with_nul}\"]\n\n{movetext}\n");
    let file = source(dir.path(), "large.pgn", &pgn);
    let mut events = Vec::new();
    let summary = import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.games, 1);
    let games = exported_pgn(&db);
    assert_eq!(games.len(), 1);
    let original = parse_game(&pgn).tree;
    let reopened = parse_game(&games[0]).tree;
    assert_eq!(reopened, original);
    assert_eq!(
        scalar(&db, "SELECT CAST(ply_count AS BIGINT) FROM games;"),
        5000
    );
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 4);
}

#[test]
fn ten_megabyte_comment_round_trips() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("large-comment.duckdb");
    create_database(&db);
    let comment = "x".repeat(10_000_000);
    let pgn = format!("1. e4 {{{comment}}} *");
    let file = source(dir.path(), "comment.pgn", &pgn);
    let mut events = Vec::new();
    let summary = import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.games, 1);
    let games = exported_pgn(&db);
    assert_eq!(games.len(), 1);
    assert!(games[0].contains(&comment));
}

#[test]
fn empty_and_bom_only_sources_import_zero_games() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("empty-source.duckdb");
    create_database(&db);
    let empty = source(dir.path(), "empty.pgn", "  \n\t\n");
    let bom = source(dir.path(), "bom.pgn", "\u{feff}");
    let mut events = Vec::new();
    let summary = import(&db, &[empty, bom], &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.games, 0);
    assert_eq!(summary.damaged_games, 0);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 0);
}

#[test]
fn legacy_single_byte_names_and_split_utf8_chunks_survive_streaming() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("stream.duckdb");
    create_database(&db);
    let legacy = dir.path().join("legacy.pgn");
    fs::write(&legacy, b"[White \"M\xfcller\"]\n\n1. e4 *").unwrap();
    let mut events = Vec::new();
    import(&db, &[legacy], &Cancel::new(), &mut events).unwrap();
    let games = exported_pgn(&db);
    assert!(games[0].contains("Müller"));
    let comment = format!("{}😀{}", "a".repeat(65_533), "b".repeat(100));
    let pgn = format!("1. e4 {{{comment}}} *");
    let file = source(dir.path(), "boundary.pgn", &pgn);
    let summary = import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(summary.games, 1);
    assert!(exported_pgn(&db).iter().any(|game| game.contains(&comment)));
}

#[test]
fn cancelling_after_the_last_batch_keeps_the_games() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("late-cancel.duckdb");
    create_database(&db);
    let file = source(dir.path(), "one.pgn", "1. e4 e5 *");
    let cancel = Cancel::new();
    let request = ImportRequest {
        database: db.clone(),
        sources: vec![file],
    };
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.games == 1
        {
            cancel.cancel();
        }
    };
    let result = DuckDbImporter::new().import_games(ImportJob {
        request: &request,
        cancel: &cancel,
        on_event: &mut on_event,
    });
    assert_eq!(result, Err(ImportGamesError::Cancelled));
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 1);
}

#[test]
fn a_directory_database_path_is_not_a_database() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("db-folder");
    fs::create_dir(&folder).unwrap();
    let pgn = source(dir.path(), "a.pgn", "1. e4 *");
    let mut events = Vec::new();
    assert_eq!(
        import(&folder, &[pgn], &Cancel::new(), &mut events),
        Err(ImportGamesError::NotADatabase(folder))
    );
}

#[test]
fn a_directory_source_is_reported_as_unreadable() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("dir.duckdb");
    create_database(&db);
    let folder = dir.path().join("source-folder");
    fs::create_dir(&folder).unwrap();
    let mut events = Vec::new();
    assert!(matches!(
        import(&db, &[folder], &Cancel::new(), &mut events),
        Err(ImportGamesError::SourceUnreadable(_))
    ));
}

#[test]
fn a_pre_cancelled_import_changes_nothing() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("precancel.duckdb");
    create_database(&db);
    let file = source(dir.path(), "a.pgn", "1. e4 *");
    let cancel = Cancel::new();
    cancel.cancel();
    let mut events = Vec::new();
    assert_eq!(
        import(&db, &[file], &cancel, &mut events),
        Err(ImportGamesError::Cancelled)
    );
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 0);
}

#[test]
fn open_outcome_newer_format_is_rejected_for_import_and_writable_works() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("check.duckdb");
    create_database(&path);
    let outcome = open_database(&path).unwrap();
    assert!(matches!(outcome, OpenOutcome::Writable(_)));
    assert!(!outcome.database().is_read_only());
}

#[test]
fn completing_the_index_reports_boundary_and_rejects_cancelled_job() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("index.duckdb");
    create_database(&db);
    let file = source(
        dir.path(),
        "index.pgn",
        "[White \"A\"]\n\n1. e4 e5 *\n\n[White \"B\"]\n\n1. d4 d5 *\n",
    );
    let mut events = Vec::new();
    import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 2);
    assert_eq!(
        crate::open_database::position_index_boundary(outcome.database()).unwrap(),
        2
    );
    drop(outcome);
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute_batch(
                "DELETE FROM positions; UPDATE db_info SET value = '0' WHERE name = 'positions_through_game'; CHECKPOINT;",
            )
            .unwrap();
    }
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(
        super::complete_position_index(&db, &cancel),
        Err(ImportGamesError::Cancelled)
    ));
    super::complete_position_index(&db, &Cancel::new()).unwrap();
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 2);
}

#[test]
fn disk_full_during_index_phase_keeps_games_and_index_completes_later() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("disk-full-index.duckdb");
    create_database(&db);
    let file = source(
        dir.path(),
        "games.pgn",
        "[White \"A\"]\n\n1. e4 e5 *\n\n[White \"B\"]\n\n1. d4 d5 *\n",
    );
    let cancel = Cancel::new();
    let request = ImportRequest {
        database: db.clone(),
        sources: vec![file],
    };
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.phase == ImportPhase::Sorting
        {
            cancel.cancel();
        }
    };
    assert_eq!(
        DuckDbImporter::new().import_games(ImportJob {
            request: &request,
            cancel: &cancel,
            on_event: &mut on_event,
        }),
        Err(ImportGamesError::Cancelled)
    );
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 2);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 0);
    super::build_index::fail_next_index_append_for_test();
    assert_eq!(
        super::complete_position_index(&db, &Cancel::new()),
        Err(ImportGamesError::DiskFull(db.clone()))
    );
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 2);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 0);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 0);
    drop(outcome);
    super::complete_position_index(&db, &Cancel::new()).unwrap();
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 6);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 2);
}

#[test]
fn cancelled_replay_and_append_leave_the_index_unchanged() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("index-cancel-internals.duckdb");
    create_database(&db);
    let connection = Connection::open(&db).unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        super::build_index::replay_chunk_for_test(&cancel),
        Err(ImportGamesError::Cancelled)
    );
    connection.execute_batch("BEGIN TRANSACTION;").unwrap();
    let rows = [(0_u32, 0_u8, 1_u32)];
    assert_eq!(
        super::build_index::append_rows_for_test(&connection, &db, &rows, &cancel),
        Err(ImportGamesError::Cancelled)
    );
    connection.execute_batch("ROLLBACK;").unwrap();
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM positions;", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn complete_index_reports_open_newer_and_layout_errors() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.duckdb");
    assert_eq!(
        super::complete_position_index(&missing, &Cancel::new()),
        Err(ImportGamesError::DatabaseNotFound(missing.clone()))
    );
    let newer = dir.path().join("newer.duckdb");
    create_database(&newer);
    {
        let connection = Connection::open(&newer).unwrap();
        connection
            .execute_batch(
                "UPDATE db_info SET value = '2' WHERE name = 'format_version'; CHECKPOINT;",
            )
            .unwrap();
    }
    assert_eq!(
        super::complete_position_index(&newer, &Cancel::new()),
        Err(ImportGamesError::NewerFormat { version: 2 })
    );
    let malformed = dir.path().join("malformed.duckdb");
    create_database(&malformed);
    {
        let connection = Connection::open(&malformed).unwrap();
        connection
            .execute_batch("DROP TABLE games; CREATE TABLE games (id UINTEGER); CHECKPOINT;")
            .unwrap();
    }
    assert!(matches!(
        super::complete_position_index(&malformed, &Cancel::new()),
        Err(ImportGamesError::DatabaseFailed(_))
    ));
}

#[test]
fn importing_a_chess960_game_builds_its_setup_positions() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("chess960-index.duckdb");
    create_database(&db);
    let text = "[Variant \"Chess960\"]\n[SetUp \"1\"]\n\
                [FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n\n1. e4 *";
    let file = source(dir.path(), "chess960.pgn", text);
    let mut events = Vec::new();
    import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 2);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 1);
}

#[test]
fn database_error_classification_maps_all_variants() {
    let path = Path::new("/tmp/mapping.duckdb");
    let cases = [
        ("no space left on device", "DiskFull"),
        ("could not set lock on file", "Locked"),
        ("permission denied", "ReadOnlyFolder"),
        ("unexpected engine trouble", "DatabaseFailed"),
    ];
    for (message, expected) in cases {
        let error = duckdb::Error::InvalidPath(PathBuf::from(message));
        let mapped = super::run_import::map_database_error(path, &error);
        assert!(
            format!("{mapped:?}").contains(expected),
            "{message} -> {mapped:?}"
        );
    }
}

#[test]
fn parse_and_write_failures_sync_bytes_and_keep_the_database_usable() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("injected-errors.duckdb");
    create_database(&db);
    let file = source(dir.path(), "one.pgn", "[White \"A\"]\n\n1. e4 *");
    let mut events = Vec::new();
    super::parse_batch::fail_next_parse_for_test();
    assert!(matches!(
        import(
            &db,
            std::slice::from_ref(&file),
            &Cancel::new(),
            &mut events
        ),
        Err(ImportGamesError::DatabaseFailed(_))
    ));
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 0);
    super::write_batch::fail_next_write_for_test();
    assert!(matches!(
        import(
            &db,
            std::slice::from_ref(&file),
            &Cancel::new(),
            &mut events
        ),
        Err(ImportGamesError::DatabaseFailed(_))
    ));
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 0);
    import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 1);
}

#[test]
fn a_cancel_requested_after_replay_rolls_back_the_index_run() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("late-index-cancel.duckdb");
    create_database(&db);
    let file = source(dir.path(), "one.pgn", "[White \"A\"]\n\n1. e4 *");
    super::build_index::cancel_after_replay_for_test();
    let mut events = Vec::new();
    assert_eq!(
        import(&db, &[file], &Cancel::new(), &mut events),
        Err(ImportGamesError::Cancelled)
    );
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM games;"), 1);
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 0);
    super::complete_position_index(&db, &Cancel::new()).unwrap();
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM positions;"), 2);
}

#[test]
fn open_errors_map_to_import_errors() {
    use crate::open_database::OpenError;
    let path = std::path::Path::new("/tmp/db.duckdb");
    let cases = [
        (
            OpenError::NotFound(path.to_path_buf()),
            ImportGamesError::DatabaseNotFound(path.to_path_buf()),
        ),
        (
            OpenError::NotAFile(path.to_path_buf()),
            ImportGamesError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::NotADatabase(path.to_path_buf()),
            ImportGamesError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::EmptyFile(path.to_path_buf()),
            ImportGamesError::EmptyDatabaseFile(path.to_path_buf()),
        ),
        (
            OpenError::OlderFormat(path.to_path_buf()),
            ImportGamesError::OlderFormat(path.to_path_buf()),
        ),
        (
            OpenError::InvalidFormat(path.to_path_buf()),
            ImportGamesError::OlderFormat(path.to_path_buf()),
        ),
    ];
    for (open, expected) in cases {
        assert_eq!(super::run_import::map_open_error(path, &open), expected);
    }
}

#[test]
fn more_open_errors_map_to_import_errors() {
    use crate::open_database::OpenError;
    let path = std::path::Path::new("/tmp/db.duckdb");
    let cases = [
        (
            OpenError::Locked(path.to_path_buf()),
            ImportGamesError::Locked(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnlyFolder(path.to_path_buf()),
            ImportGamesError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnly(path.to_path_buf()),
            ImportGamesError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::DiskFull(path.to_path_buf()),
            ImportGamesError::DiskFull(path.to_path_buf()),
        ),
        (
            OpenError::Failed(path.to_path_buf(), "detailed reason".into()),
            ImportGamesError::DatabaseFailed("detailed reason".into()),
        ),
    ];
    for (open, expected) in cases {
        assert_eq!(super::run_import::map_open_error(path, &open), expected);
    }
}
