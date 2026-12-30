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
use kingfisher_domain::parse_pgn::{parse_game, split_games};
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

fn info_value(database: &Path, name: &str) -> Option<String> {
    let outcome = open_database(database).unwrap();
    let database = outcome.into_database();
    let connection = database.connection().unwrap();
    store_schema::read_info(&connection, name).unwrap()
}

fn all_position_hashes(database: &Path) -> Vec<u32> {
    let outcome = open_database(database).unwrap();
    let database = outcome.into_database();
    let connection = database.connection().unwrap();
    let mut statement = connection.prepare("SELECT hash FROM positions;").unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<u32>, _>>()
        .unwrap()
}

fn exported_pgn(database: &Path) -> Vec<String> {
    let outcome = open_database(database).unwrap();
    let database = outcome.into_database();
    let connection = database.connection().unwrap();
    let mut statement = connection
        .prepare("SELECT tags, moves, movetext, result FROM games ORDER BY id;")
        .unwrap();
    let mut rows = statement.query([]).unwrap();
    let mut games = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        let tags: Vec<u8> = row.get(0).unwrap();
        let moves: Vec<u8> = row.get(1).unwrap();
        let movetext: Option<String> = row.get(2).unwrap();
        let result: String = row.get(3).unwrap();
        let outcome = Outcome::from_token(result.trim()).unwrap_or(Outcome::Unknown);
        games.push(
            store_game::decode_stored_pgn(&tags, &moves, movetext.as_deref(), outcome).unwrap(),
        );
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
fn a_small_import_appends_one_sorted_run_and_keeps_the_run_count() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("runs.duckdb");
    create_database(&db);
    let first = source(dir.path(), "first.pgn", &distinct_games(10));
    let mut events = Vec::new();
    import(&db, &[first], &Cancel::new(), &mut events).unwrap();
    assert_eq!(info_value(&db, "position_runs").as_deref(), Some("1"));
    let second = source(dir.path(), "second.pgn", "[White \"C\"]\n\n1. c4 c5 *\n");
    import(&db, &[second], &Cancel::new(), &mut events).unwrap();
    assert_eq!(info_value(&db, "position_runs").as_deref(), Some("2"));
}

#[test]
fn more_than_sixteen_runs_are_compacted_into_one_sorted_run() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("compact-runs.duckdb");
    create_database(&db);
    let mut events = Vec::new();
    let first = source(dir.path(), "base.pgn", &distinct_games(100));
    import(&db, &[first], &Cancel::new(), &mut events).unwrap();
    assert_eq!(info_value(&db, "position_runs").as_deref(), Some("1"));
    for index in 1..=15_u32 {
        let pgn = format!("[White \"P{index}\"]\n\n1. d4 *");
        let file = source(dir.path(), &format!("game-{index}.pgn"), &pgn);
        import(&db, &[file], &Cancel::new(), &mut events).unwrap();
        assert_eq!(
            info_value(&db, "position_runs").as_deref(),
            Some((index + 1).to_string().as_str()),
            "after {index} extra imports"
        );
    }
    let last = source(dir.path(), "game-16.pgn", "[White \"P16\"]\n\n1. c4 *");
    import(&db, &[last], &Cancel::new(), &mut events).unwrap();
    assert_eq!(info_value(&db, "position_runs").as_deref(), Some("1"));
    let hashes = all_position_hashes(&db);
    assert!(hashes.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn more_than_a_quarter_new_positions_are_compacted_into_one_sorted_run() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("compact-ratio.duckdb");
    create_database(&db);
    let mut events = Vec::new();
    let first = source(dir.path(), "small.pgn", "1. e4 *");
    import(&db, &[first], &Cancel::new(), &mut events).unwrap();
    let second = source(
        dir.path(),
        "bigger.pgn",
        "[White \"B\"]\n\n1. d4 d5 2. c4 e6 *",
    );
    import(&db, &[second], &Cancel::new(), &mut events).unwrap();
    assert_eq!(info_value(&db, "position_runs").as_deref(), Some("1"));
    let hashes = all_position_hashes(&db);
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
        started.elapsed() < Duration::from_secs(10),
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
        elapsed < Duration::from_secs(1),
        "decoding took {elapsed:?}"
    );
    assert_eq!(out.chars().count(), bytes.len());
    assert!(out.chars().all(|ch| ch == 'à'));
}

#[test]
fn a_repeated_import_compacts_runs_left_by_an_interrupted_import() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("interrupted.duckdb");
    create_database(&db);
    let moves = [
        "1. e4 *",
        "1. d4 *",
        "1. c4 *",
        "1. Nf3 *",
        "1. g3 *",
        "1. b3 *",
        "1. f4 *",
        "1. Nc3 *",
        "1. e4 e5 *",
        "1. d4 d5 *",
    ];
    let mut text = String::new();
    for index in 0..17_usize {
        let movetext = moves[index % moves.len()];
        text.push_str(&format!("[White \"W{index}\"]\n\n{movetext}\n\n"));
    }
    let file = source(dir.path(), "interrupted.pgn", &text);
    write_unfinished_runs(&db, &text);
    assert_eq!(info_value(&db, "position_runs").as_deref(), Some("17"));
    let mut events = Vec::new();
    let summary = import(
        &db,
        std::slice::from_ref(&file),
        &Cancel::new(),
        &mut events,
    )
    .unwrap();
    assert_eq!(summary.games, 0);
    assert_eq!(summary.skipped_games, 17);
    assert_eq!(info_value(&db, "position_runs").as_deref(), Some("1"));
    let hashes = all_position_hashes(&db);
    assert!(hashes.windows(2).all(|pair| pair[0] <= pair[1]));
}

fn write_unfinished_runs(db: &Path, text: &str) {
    let outcome = open_database(db).unwrap();
    let database = outcome.into_database();
    let session = database.write_session().unwrap();
    let mut writer = super::write_batch::BatchWriter::new(session.connection(), db).unwrap();
    let cancel = Cancel::new();
    let mut stats = super::write_batch::ImportStats::default();
    for (index, range) in split_games(text).into_iter().enumerate() {
        let raw = [super::read_games::RawGame {
            text: text[range].to_owned(),
            offset: 0,
            too_large: false,
        }];
        let prepared = super::parse_batch::parse_batch(&raw, index as u64 + 1, &cancel).unwrap();
        writer.write_batch(&prepared, &cancel, &mut stats).unwrap();
    }
}

#[test]
fn compacting_positions_is_reported_as_a_sorting_phase() {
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
        elapsed < std::time::Duration::from_secs(1),
        "cancel took {elapsed:?}, result {result:?}"
    );
    assert_eq!(result, Err(ImportGamesError::Cancelled));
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
fn writer_sorting_refuses_a_cancelled_job_and_sorts_when_allowed() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("sort.duckdb");
    create_database(&db);
    let file = source(
        dir.path(),
        "sort.pgn",
        "[White \"A\"]\n\n1. e4 e5 *\n\n[White \"B\"]\n\n1. d4 d5 *\n",
    );
    let mut events = Vec::new();
    import(&db, &[file], &Cancel::new(), &mut events).unwrap();
    let connection = Connection::open(&db).unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(
        super::write_batch::sort_positions(&connection, &db, &cancel),
        Err(ImportGamesError::Cancelled)
    ));
    super::write_batch::sort_positions(&connection, &db, &Cancel::new()).unwrap();
    super::write_batch::checkpoint(&connection, &db).unwrap();
    let bad = connection.execute_batch("NOT VALID SQL;").unwrap_err();
    assert_eq!(
        super::run_import::map_database_error(&db, &bad),
        ImportGamesError::DatabaseFailed
    );
    let disk_full = duckdb::Error::InvalidPath(std::path::PathBuf::from("no space left on device"));
    assert_eq!(
        super::run_import::map_database_error(&db, &disk_full),
        ImportGamesError::DiskFull(db.clone())
    );
    let locked = duckdb::Error::InvalidPath(std::path::PathBuf::from("could not set lock on file"));
    assert_eq!(
        super::run_import::map_database_error(&db, &locked),
        ImportGamesError::Locked(db.clone())
    );
    let readonly = duckdb::Error::InvalidPath(std::path::PathBuf::from("permission denied"));
    assert_eq!(
        super::run_import::map_database_error(&db, &readonly),
        ImportGamesError::ReadOnlyFolder(db.clone())
    );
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
            OpenError::Failed(path.to_path_buf()),
            ImportGamesError::DatabaseFailed,
        ),
    ];
    for (open, expected) in cases {
        assert_eq!(super::run_import::map_open_error(path, &open), expected);
    }
}
