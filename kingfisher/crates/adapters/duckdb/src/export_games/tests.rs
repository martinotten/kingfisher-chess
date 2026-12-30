use std::fs;
use std::path::{Path, PathBuf};

use duckdb::Connection;
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesPort, ExportJob, ExportQuery, ExportSelection, GameId,
};
use kingfisher_app::import_games::{ImportGamesPort, ImportJob, ImportRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::parse_pgn::parse_pgn;
use tempfile::tempdir;

use super::DuckDbExporter;
use crate::import_games::DuckDbImporter;
use crate::open_database::store_schema;

fn create_database(path: &Path) {
    let connection = Connection::open(path).unwrap();
    store_schema::create_schema(&connection, "Export", "").unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
}

fn imported(dir: &Path, name: &str, pgn: &str) -> PathBuf {
    let database = dir.join(name);
    create_database(&database);
    let source = dir.join(format!("{name}.pgn"));
    fs::write(&source, pgn).unwrap();
    let request = ImportRequest {
        database: database.clone(),
        sources: vec![source],
    };
    let mut on_event = |_| {};
    DuckDbImporter::new()
        .import_games(ImportJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut on_event,
        })
        .unwrap();
    database
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn export_to(
    database: &Path,
    target: &Path,
    selection: ExportSelection,
) -> Result<(), ExportGamesError> {
    let port = DuckDbExporter::new();
    let mut writer = port.open_writer(target)?;
    let query = ExportQuery {
        database: database.to_path_buf(),
        selection,
    };
    let cancel = Cancel::new();
    let mut write_game = |pgn: &str| writer.write_all(pgn.as_bytes());
    let result = port.export_games(ExportJob {
        query: &query,
        cancel: &cancel,
        write_game: &mut write_game,
    });
    drop(write_game);
    match result {
        Ok(()) => writer.commit(),
        Err(error) => {
            writer.abort();
            Err(error)
        }
    }
}

#[test]
fn exporting_everything_keeps_every_tree_and_tag() {
    let dir = tempdir().unwrap();
    let first = "[Event \"First\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 {note} (1. d4 d5) e5 1-0";
    let second = "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n[Result \"*\"]\n\n1. e4 *";
    let database = imported(dir.path(), "all.duckdb", &format!("{first}\n\n{second}\n"));
    let target = dir.path().join("all.pgn");
    export_to(&database, &target, ExportSelection::All).unwrap();
    let text = fs::read_to_string(&target).unwrap();
    let exported = parse_pgn(&text);
    assert_eq!(exported.len(), 2);
    assert_eq!(exported[0].tree, parse_pgn(first)[0].tree);
    assert_eq!(exported[1].tree, parse_pgn(second)[0].tree);
    assert!(text.ends_with("\n\n"));
}

#[test]
fn a_selection_exports_in_the_requested_order_and_missing_ids_fail() {
    let dir = tempdir().unwrap();
    let pgn = "[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *\n\n[White \"C\"]\n\n1. c4 *\n";
    let database = imported(dir.path(), "selection.duckdb", pgn);
    let target = dir.path().join("selected.pgn");
    export_to(
        &database,
        &target,
        ExportSelection::Games(vec![GameId(3), GameId(1)]),
    )
    .unwrap();
    let text = fs::read_to_string(&target).unwrap();
    let exported = parse_pgn(&text);
    assert_eq!(exported.len(), 2);
    assert_eq!(exported[0].tree.tags()[0].value, "C");
    assert_eq!(exported[1].tree.tags()[0].value, "A");

    fs::write(&target, b"old").unwrap();
    let result = export_to(
        &database,
        &target,
        ExportSelection::Games(vec![GameId(1), GameId(99)]),
    );
    assert_eq!(result, Err(ExportGamesError::GameNotFound(GameId(99))));
    assert_eq!(fs::read(&target).unwrap(), b"old");
    let result = export_to(
        &database,
        &target,
        ExportSelection::Games(vec![GameId(u64::from(u32::MAX) + 1)]),
    );
    assert_eq!(
        result,
        Err(ExportGamesError::GameNotFound(GameId(
            u64::from(u32::MAX) + 1
        )))
    );
    assert_eq!(fs::read(&target).unwrap(), b"old");
}

#[test]
fn an_empty_selection_creates_an_empty_file() {
    let dir = tempdir().unwrap();
    let database = imported(dir.path(), "empty.duckdb", "1. e4 *");
    let target = dir.path().join("empty.pgn");
    export_to(&database, &target, ExportSelection::Games(Vec::new())).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"");
}

#[test]
fn cancellation_stops_an_export_and_leaves_the_target_untouched() {
    let dir = tempdir().unwrap();
    let pgn = "[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *\n";
    let database = imported(dir.path(), "cancel.duckdb", pgn);
    let target = dir.path().join("cancel.pgn");
    fs::write(&target, b"old").unwrap();
    let port = DuckDbExporter::new();
    let mut writer = port.open_writer(&target).unwrap();
    let query = ExportQuery {
        database,
        selection: ExportSelection::All,
    };
    let cancel = Cancel::new();
    let mut count = 0;
    let mut write_game = |pgn: &str| {
        count += 1;
        writer.write_all(pgn.as_bytes())?;
        cancel.cancel();
        Ok(())
    };
    let result = port.export_games(ExportJob {
        query: &query,
        cancel: &cancel,
        write_game: &mut write_game,
    });
    drop(write_game);
    assert_eq!(result, Err(ExportGamesError::Cancelled));
    writer.abort();
    assert_eq!(fs::read(&target).unwrap(), b"old");
    assert_eq!(count, 1);

    let pre = Cancel::new();
    pre.cancel();
    let mut write_game = |_pgn: &str| Ok(());
    let result = port.export_games(ExportJob {
        query: &query,
        cancel: &pre,
        write_game: &mut write_game,
    });
    assert_eq!(result, Err(ExportGamesError::Cancelled));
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
    let target = dir.path().join("newer.pgn");
    export_to(&database, &target, ExportSelection::All).unwrap();
    assert_eq!(parse_pgn(&fs::read_to_string(&target).unwrap()).len(), 1);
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
    let target = dir.path().join("result.pgn");
    export_to(&database, &target, ExportSelection::All).unwrap();
    let parsed = parse_pgn(&fs::read_to_string(&target).unwrap());
    assert_eq!(
        parsed[0].tree.outcome(),
        kingfisher_domain::game_tree::Outcome::Unknown
    );
}

#[test]
fn database_errors_keep_the_target_old() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("target.pgn");
    fs::write(&target, b"old").unwrap();
    let missing = dir.path().join("missing.duckdb");
    assert_eq!(
        export_to(&missing, &target, ExportSelection::All),
        Err(ExportGamesError::DatabaseNotFound(missing.clone()))
    );
    let text = dir.path().join("text.duckdb");
    fs::write(&text, b"not a database").unwrap();
    assert_eq!(
        export_to(&text, &target, ExportSelection::All),
        Err(ExportGamesError::NotADatabase(text.clone()))
    );
    let empty = dir.path().join("empty.duckdb");
    fs::write(&empty, b"").unwrap();
    assert_eq!(
        export_to(&empty, &target, ExportSelection::All),
        Err(ExportGamesError::EmptyDatabaseFile(empty.clone()))
    );
    let folder = dir.path().join("folder.duckdb");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        export_to(&folder, &target, ExportSelection::All),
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
        export_to(&older, &target, ExportSelection::All),
        Err(ExportGamesError::OlderFormat(older.clone()))
    );
    let locked = dir.path().join("locked.duckdb");
    create_database(&locked);
    let _holder = crate::open_database::lock_database::hold_in_child_process(&locked);
    assert_eq!(
        export_to(&locked, &target, ExportSelection::All),
        Err(ExportGamesError::Locked(locked.clone()))
    );
    assert_eq!(fs::read(&target).unwrap(), b"old");
}

#[test]
fn atomic_writers_publish_on_commit_and_remove_on_abort() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("out.pgn");
    let port = DuckDbExporter::new();
    let mut writer = port.open_writer(&target).unwrap();
    writer.write_all(b"new").unwrap();
    assert!(!target.exists());
    writer.abort();
    assert!(!target.exists());
    assert!(names(dir.path()).is_empty());

    let mut writer = port.open_writer(&target).unwrap();
    writer.write_all(b"first").unwrap();
    writer.commit().unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"first");

    let mut writer = port.open_writer(&target).unwrap();
    writer.write_all(b"second").unwrap();
    drop(writer);
    assert_eq!(fs::read(&target).unwrap(), b"first");
    assert_eq!(names(dir.path()), vec!["out.pgn"]);
}

#[test]
fn a_read_only_target_or_folder_is_refused() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("readonly.pgn");
    fs::write(&target, b"old").unwrap();
    let original = fs::metadata(&target).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&target, readonly).unwrap();
    let port = DuckDbExporter::new();
    let result = port.open_writer(&target);
    fs::set_permissions(&target, original).unwrap();
    match result {
        Err(ExportGamesError::TargetReadOnly(path)) => assert_eq!(path, target),
        _ => panic!("expected read-only target"),
    }
    assert_eq!(fs::read(&target).unwrap(), b"old");

    #[cfg(target_os = "linux")]
    {
        let readonly_target =
            std::path::PathBuf::from(format!("/sys/kf-export-{}.pgn", std::process::id()));
        let result = port.open_writer(&readonly_target);
        assert!(matches!(result, Err(ExportGamesError::ReadOnlyFolder(_))));
        assert!(!readonly_target.exists());
    }
}

#[test]
fn opening_a_writer_refuses_bad_targets() {
    let dir = tempdir().unwrap();
    let port = DuckDbExporter::new();
    assert_eq!(
        port.open_writer(Path::new("")).err(),
        Some(ExportGamesError::InvalidTarget)
    );
    assert!(matches!(
        port.open_writer(&dir.path().join("missing").join("out.pgn")),
        Err(ExportGamesError::Failed(_))
    ));
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    assert!(matches!(
        port.open_writer(&folder),
        Err(ExportGamesError::Failed(_))
    ));
}

#[cfg(unix)]
#[test]
fn atomic_writers_follow_symlinks_and_keep_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempdir().unwrap();
    let real = dir.path().join("real.pgn");
    fs::write(&real, b"old").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    let link = dir.path().join("link.pgn");
    symlink("real.pgn", &link).unwrap();
    let port = DuckDbExporter::new();
    let mut writer = port.open_writer(&link).unwrap();
    writer.write_all(b"new").unwrap();
    writer.commit().unwrap();
    assert_eq!(fs::read(&real).unwrap(), b"new");
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let loop_a = dir.path().join("loop-a");
    let loop_b = dir.path().join("loop-b");
    symlink("loop-b", &loop_a).unwrap();
    symlink("loop-a", &loop_b).unwrap();
    assert!(matches!(
        port.open_writer(&loop_a),
        Err(ExportGamesError::Failed(_))
    ));

    let dangling = dir.path().join("dangling.pgn");
    symlink("created.pgn", &dangling).unwrap();
    let mut writer = port.open_writer(&dangling).unwrap();
    writer.write_all(b"made").unwrap();
    writer.commit().unwrap();
    assert_eq!(fs::read(dir.path().join("created.pgn")).unwrap(), b"made");
    assert!(
        fs::symlink_metadata(&dangling)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn malformed_games_table_and_corrupt_rows_fail_without_touching_the_target() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("target.pgn");
    fs::write(&target, b"old").unwrap();
    let missing_table = imported(dir.path(), "missing-table.duckdb", "1. e4 *");
    {
        let connection = Connection::open(&missing_table).unwrap();
        connection
            .execute_batch("DROP TABLE games; CHECKPOINT;")
            .unwrap();
    }
    assert!(matches!(
        export_to(&missing_table, &target, ExportSelection::All),
        Err(ExportGamesError::Failed(_))
    ));
    assert!(matches!(
        export_to(
            &missing_table,
            &target,
            ExportSelection::Games(vec![GameId(1)])
        ),
        Err(ExportGamesError::Failed(_))
    ));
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
        export_to(&bad_types, &target, ExportSelection::All),
        Err(ExportGamesError::Failed(_))
    ));
    assert!(matches!(
        export_to(&bad_types, &target, ExportSelection::Games(vec![GameId(1)])),
        Err(ExportGamesError::Failed(_))
    ));
    assert_eq!(fs::read(&target).unwrap(), b"old");
}

#[test]
fn a_corrupt_stored_move_fails_export_without_touching_the_target() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("corrupt-target.pgn");
    fs::write(&target, b"old").unwrap();
    let corrupt = imported(dir.path(), "corrupt.duckdb", "1. e4 *");
    {
        let connection = Connection::open(&corrupt).unwrap();
        connection
            .execute("UPDATE games SET moves = ?;", [vec![250_u8]])
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    assert!(matches!(
        export_to(&corrupt, &target, ExportSelection::All),
        Err(ExportGamesError::Failed(_))
    ));
    assert_eq!(fs::read(&target).unwrap(), b"old");
}

#[test]
fn cancelling_between_selected_ids_aborts_export() {
    let dir = tempdir().unwrap();
    let pgn = "[White \"A\"]\n\n1. e4 *\n\n[White \"B\"]\n\n1. d4 *\n";
    let database = imported(dir.path(), "cancel-ids.duckdb", pgn);
    let target = dir.path().join("cancel-ids.pgn");
    let port = DuckDbExporter::new();
    let mut writer = port.open_writer(&target).unwrap();
    let query = ExportQuery {
        database,
        selection: ExportSelection::Games(vec![GameId(2), GameId(1)]),
    };
    let cancel = Cancel::new();
    let mut count = 0;
    let mut write_game = |pgn: &str| {
        count += 1;
        writer.write_all(pgn.as_bytes())?;
        cancel.cancel();
        Ok(())
    };
    let result = port.export_games(ExportJob {
        query: &query,
        cancel: &cancel,
        write_game: &mut write_game,
    });
    drop(write_game);
    writer.abort();
    assert_eq!(result, Err(ExportGamesError::Cancelled));
    assert_eq!(count, 1);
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

#[cfg(unix)]
#[test]
fn a_read_only_database_folder_is_handled_by_export() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let folder = dir.path().join("db");
    fs::create_dir(&folder).unwrap();
    let database = imported(&folder, "readonly.duckdb", "1. e4 *");
    let target = dir.path().join("target.pgn");
    fs::write(&target, b"old").unwrap();
    let probe = folder.join(".probe");
    let original = fs::metadata(&folder).unwrap().permissions();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let enforced = fs::write(&probe, b"x").is_err();
    let _removed = fs::remove_file(&probe);
    let result = export_to(&database, &target, ExportSelection::All);
    fs::set_permissions(&folder, original).unwrap();
    if enforced {
        assert_eq!(result, Err(ExportGamesError::ReadOnlyFolder(database)));
        assert_eq!(fs::read(&target).unwrap(), b"old");
    } else {
        assert!(result.is_ok());
    }
}
