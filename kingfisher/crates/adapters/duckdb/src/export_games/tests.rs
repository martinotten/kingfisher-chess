use std::fs;
use std::path::{Path, PathBuf};

use duckdb::{Connection, params};
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesPort, ExportJob, ExportQuery, ExportSelection, GameId,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::parse_pgn::parse_pgn;
use tempfile::tempdir;

use super::DuckDbExporter;
use crate::open_database::store_schema;
use crate::store_game;

fn create_database(path: &Path) {
    let connection = Connection::open(path).unwrap();
    store_schema::create_schema(&connection, "Export", "").unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
}

fn imported(dir: &Path, name: &str, pgn: &str) -> PathBuf {
    let database = dir.join(name);
    create_database(&database);
    let connection = Connection::open(&database).unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    for (index, parsed) in parse_pgn(pgn).into_iter().enumerate() {
        let stored = store_game::encode_parsed_tree(&parsed.tree).unwrap();
        let id = u32::try_from(index + 1).unwrap();
        appender
            .append_row(params![
                id,
                stored.fingerprint,
                stored.white,
                stored.white_rating,
                stored.white_title,
                stored.black,
                stored.black_rating,
                stored.black_title,
                stored.event,
                stored.site,
                stored.round,
                stored.date,
                stored.date_key,
                stored.result(),
                stored.time_control,
                stored.ply_count,
                stored.start_fen,
                stored.moves,
                stored.tag_names,
                stored.tag_values,
                stored.movetext,
            ])
            .unwrap();
    }
    appender.flush().unwrap();
    drop(appender);
    connection.execute_batch("CHECKPOINT;").unwrap();
    database
}

fn export_to_string(
    database: &Path,
    selection: ExportSelection,
) -> Result<String, ExportGamesError> {
    let query = ExportQuery {
        database: database.to_path_buf(),
        selection,
    };
    let cancel = Cancel::new();
    let mut out = String::new();
    let mut write_game = |pgn: &str| {
        out.push_str(pgn);
        Ok(())
    };
    DuckDbExporter::new()
        .export_games(ExportJob {
            query: &query,
            cancel: &cancel,
            write_game: &mut write_game,
        })
        .map(|()| out)
}

#[test]
fn exporting_everything_keeps_every_tree_and_tag() {
    let dir = tempdir().unwrap();
    let first = "[Event \"First\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 {note} (1. d4 d5) e5 1-0";
    let second = "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n[Result \"*\"]\n\n1. e4 *";
    let database = imported(dir.path(), "all.duckdb", &format!("{first}\n\n{second}\n"));
    let text = export_to_string(&database, ExportSelection::All).unwrap();
    let exported = parse_pgn(&text);
    assert_eq!(exported.len(), 2);
    assert_eq!(exported[0].tree, parse_pgn(first)[0].tree);
    assert_eq!(exported[1].tree, parse_pgn(second)[0].tree);
    assert!(text.ends_with("\n\n"));
}

#[test]
fn a_selection_exports_in_order_and_missing_ids_fail() {
    let dir = tempdir().unwrap();
    let pgn = "[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *\n\n[White \"C\"]\n\n1. c4 *\n";
    let database = imported(dir.path(), "selection.duckdb", pgn);
    let text = export_to_string(
        &database,
        ExportSelection::Games(vec![GameId(3), GameId(1)]),
    )
    .unwrap();
    let exported = parse_pgn(&text);
    assert_eq!(exported.len(), 2);
    assert_eq!(exported[0].tree.tags()[0].value, "C");
    assert_eq!(exported[1].tree.tags()[0].value, "A");
    assert_eq!(
        export_to_string(
            &database,
            ExportSelection::Games(vec![GameId(1), GameId(99)])
        ),
        Err(ExportGamesError::GameNotFound(GameId(99)))
    );
    assert_eq!(
        export_to_string(
            &database,
            ExportSelection::Games(vec![GameId(u64::from(u32::MAX) + 1)])
        ),
        Err(ExportGamesError::GameNotFound(GameId(
            u64::from(u32::MAX) + 1
        )))
    );
}

#[test]
fn an_empty_selection_exports_nothing() {
    let dir = tempdir().unwrap();
    let database = imported(dir.path(), "empty.duckdb", "1. e4 *");
    assert_eq!(
        export_to_string(&database, ExportSelection::Games(Vec::new())).unwrap(),
        ""
    );
}

#[test]
fn cancellation_stops_an_export_and_after_commit_is_success() {
    let dir = tempdir().unwrap();
    let pgn = "[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *\n";
    let database = imported(dir.path(), "cancel.duckdb", pgn);
    let query = ExportQuery {
        database,
        selection: ExportSelection::All,
    };
    let cancel = Cancel::new();
    let mut count = 0;
    let mut write_game = |_pgn: &str| {
        count += 1;
        cancel.cancel();
        Ok(())
    };
    let result = DuckDbExporter::new().export_games(ExportJob {
        query: &query,
        cancel: &cancel,
        write_game: &mut write_game,
    });
    drop(write_game);
    assert_eq!(result, Err(ExportGamesError::Cancelled));
    assert_eq!(count, 1);
    let pre = Cancel::new();
    pre.cancel();
    let mut write_game = |_pgn: &str| Ok(());
    assert_eq!(
        DuckDbExporter::new().export_games(ExportJob {
            query: &query,
            cancel: &pre,
            write_game: &mut write_game,
        }),
        Err(ExportGamesError::Cancelled)
    );
}

#[test]
fn cancelling_between_selected_ids_aborts_export() {
    let dir = tempdir().unwrap();
    let pgn = "[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *\n";
    let database = imported(dir.path(), "cancel-ids.duckdb", pgn);
    let query = ExportQuery {
        database,
        selection: ExportSelection::Games(vec![GameId(2), GameId(1)]),
    };
    let cancel = Cancel::new();
    let mut count = 0;
    let mut write_game = |_pgn: &str| {
        count += 1;
        cancel.cancel();
        Ok(())
    };
    let result = DuckDbExporter::new().export_games(ExportJob {
        query: &query,
        cancel: &cancel,
        write_game: &mut write_game,
    });
    drop(write_game);
    assert_eq!(result, Err(ExportGamesError::Cancelled));
    assert_eq!(count, 1);
}

#[test]
fn a_newer_format_database_can_be_exported_read_only() {
    let dir = tempdir().unwrap();
    let database = imported(dir.path(), "newer.duckdb", "1. e4 *");
    {
        let connection = Connection::open(&database).unwrap();
        connection
            .execute(
                "UPDATE db_info SET value = '2' WHERE name = 'format_version';",
                [],
            )
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let before = fs::read(&database).unwrap();
    let text = export_to_string(&database, ExportSelection::All).unwrap();
    assert_eq!(parse_pgn(&text).len(), 1);
    assert_eq!(fs::read(&database).unwrap(), before);
}

#[test]
fn an_unknown_stored_result_falls_back_to_unknown() {
    let dir = tempdir().unwrap();
    let database = imported(dir.path(), "result.duckdb", "[Result \"1-0\"]\n\n1. e4 1-0");
    {
        let connection = Connection::open(&database).unwrap();
        connection
            .execute("UPDATE games SET result = 'weird';", [])
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let text = export_to_string(&database, ExportSelection::All).unwrap();
    let parsed = parse_pgn(&text);
    assert_eq!(
        parsed[0].tree.outcome(),
        kingfisher_domain::game_tree::Outcome::Unknown
    );
}

#[test]
fn database_errors_are_typed_and_keep_their_detail() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.duckdb");
    assert_eq!(
        export_to_string(&missing, ExportSelection::All),
        Err(ExportGamesError::DatabaseNotFound(missing.clone()))
    );
    let text = dir.path().join("text.duckdb");
    fs::write(&text, b"not a database").unwrap();
    assert_eq!(
        export_to_string(&text, ExportSelection::All),
        Err(ExportGamesError::NotADatabase(text.clone()))
    );
    let empty = dir.path().join("empty.duckdb");
    fs::write(&empty, b"").unwrap();
    assert_eq!(
        export_to_string(&empty, ExportSelection::All),
        Err(ExportGamesError::EmptyDatabaseFile(empty.clone()))
    );
    let folder = dir.path().join("folder.duckdb");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        export_to_string(&folder, ExportSelection::All),
        Err(ExportGamesError::NotADatabase(folder))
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
        export_to_string(&older, ExportSelection::All),
        Err(ExportGamesError::OlderFormat(older.clone()))
    );
    let locked = dir.path().join("locked.duckdb");
    create_database(&locked);
    let _holder = crate::open_database::lock_database::hold_in_child_process(&locked);
    assert_eq!(
        export_to_string(&locked, ExportSelection::All),
        Err(ExportGamesError::Locked(locked.clone()))
    );
}

#[test]
fn malformed_tables_report_their_detail() {
    let dir = tempdir().unwrap();
    let missing_table = imported(dir.path(), "missing-table.duckdb", "1. e4 *");
    {
        let connection = Connection::open(&missing_table).unwrap();
        connection
            .execute_batch("DROP TABLE games; CHECKPOINT;")
            .unwrap();
    }
    let error = export_to_string(&missing_table, ExportSelection::All).unwrap_err();
    assert!(matches!(error, ExportGamesError::Failed(_)));
    assert!(error.to_string().contains("games"));
    let bad_types = imported(dir.path(), "bad-types.duckdb", "1. e4 *");
    {
        let connection = Connection::open(&bad_types).unwrap();
        connection
            .execute_batch(
                "DROP TABLE games;
                 CREATE TABLE games (tags VARCHAR, moves VARCHAR, movetext VARCHAR, result VARCHAR);
                 INSERT INTO games VALUES ('x', 'y', NULL, '1-0');
                 CHECKPOINT;",
            )
            .unwrap();
    }
    assert!(matches!(
        export_to_string(&bad_types, ExportSelection::All),
        Err(ExportGamesError::Failed(_))
    ));
    assert!(matches!(
        export_to_string(&bad_types, ExportSelection::Games(vec![GameId(1)])),
        Err(ExportGamesError::Failed(_))
    ));
}

#[test]
fn a_selected_row_with_a_wrong_column_type_reports_a_failure() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wrong-type.duckdb");
    create_database(&path);
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "DROP TABLE games;
             CREATE TABLE games (
                id UINTEGER, white VARCHAR, white_rating VARCHAR, white_title VARCHAR,
                black VARCHAR, black_rating INTEGER, black_title VARCHAR, event VARCHAR,
                site VARCHAR, round VARCHAR, date VARCHAR, date_key INTEGER,
                time_control VARCHAR, start_fen VARCHAR, moves BLOB, tag_names BLOB,
                tag_values BLOB, movetext VARCHAR, result VARCHAR
             );
             INSERT INTO games (id, white, white_rating) VALUES (1, 'A', 'not-a-number');
             CHECKPOINT;",
        )
        .unwrap();
    let result = export_to_string(&path, ExportSelection::Games(vec![GameId(1)]));
    assert!(
        matches!(result, Err(ExportGamesError::Failed(_))),
        "{result:?}"
    );
}

#[test]
fn a_corrupt_stored_move_reports_its_detail() {
    let dir = tempdir().unwrap();
    let corrupt = imported(dir.path(), "corrupt.duckdb", "1. e4 *");
    {
        let connection = Connection::open(&corrupt).unwrap();
        connection
            .execute("UPDATE games SET moves = ?;", [vec![250_u8]])
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let error = export_to_string(&corrupt, ExportSelection::All).unwrap_err();
    assert!(matches!(error, ExportGamesError::Failed(_)));
    assert!(error.to_string().contains("move"));
}

#[test]
fn open_errors_map_to_export_errors() {
    use crate::open_database::OpenError;
    let path = Path::new("/tmp/db.duckdb");
    let cases = [
        (
            OpenError::NotFound(path.to_path_buf()),
            ExportGamesError::DatabaseNotFound(path.to_path_buf()),
        ),
        (
            OpenError::NotAFile(path.to_path_buf()),
            ExportGamesError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::NotADatabase(path.to_path_buf()),
            ExportGamesError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::EmptyFile(path.to_path_buf()),
            ExportGamesError::EmptyDatabaseFile(path.to_path_buf()),
        ),
        (
            OpenError::OlderFormat(path.to_path_buf()),
            ExportGamesError::OlderFormat(path.to_path_buf()),
        ),
        (
            OpenError::InvalidFormat(path.to_path_buf()),
            ExportGamesError::OlderFormat(path.to_path_buf()),
        ),
    ];
    for (open, expected) in cases {
        assert_eq!(super::run_export::map_open_error(path, &open), expected);
    }
}

#[test]
fn more_open_errors_map_to_export_errors() {
    use crate::open_database::OpenError;
    let path = Path::new("/tmp/db.duckdb");
    let cases = [
        (
            OpenError::Locked(path.to_path_buf()),
            ExportGamesError::Locked(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnlyFolder(path.to_path_buf()),
            ExportGamesError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnly(path.to_path_buf()),
            ExportGamesError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::DiskFull(path.to_path_buf()),
            ExportGamesError::DiskFull(path.to_path_buf()),
        ),
        (
            OpenError::Failed(path.to_path_buf(), "detailed reason".into()),
            ExportGamesError::Failed("detailed reason".into()),
        ),
    ];
    for (open, expected) in cases {
        assert_eq!(super::run_export::map_open_error(path, &open), expected);
    }
}
#[test]
fn export_errors_name_the_failure() {
    let path = std::path::Path::new("/tmp/d");
    let messages = [
        ExportGamesError::InvalidTarget.to_string(),
        ExportGamesError::DatabaseNotFound(path.into()).to_string(),
        ExportGamesError::NotADatabase(path.into()).to_string(),
        ExportGamesError::EmptyDatabaseFile(path.into()).to_string(),
        ExportGamesError::OlderFormat(path.into()).to_string(),
        ExportGamesError::Locked(path.into()).to_string(),
        ExportGamesError::ReadOnlyFolder(path.into()).to_string(),
        ExportGamesError::TargetReadOnly(path.into()).to_string(),
        ExportGamesError::DiskFull(path.into()).to_string(),
        ExportGamesError::GameNotFound(GameId(9)).to_string(),
        ExportGamesError::Cancelled.to_string(),
        ExportGamesError::Failed("why".into()).to_string(),
    ];
    let expected = [
        "not valid",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "GameId(9)",
        "cancelled",
        "why",
    ];
    for (message, needle) in messages.iter().zip(expected) {
        assert!(message.contains(needle), "{message} lacks {needle}");
    }
}
