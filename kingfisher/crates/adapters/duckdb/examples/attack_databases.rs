//! Temporary helper used to attack the database during an import.

use std::path::PathBuf;

use kingfisher_app::create_database::{CreateDatabasePort, CreateDatabaseRequest};
use kingfisher_app::import_games::{ImportEvent, ImportGamesPort, ImportJob, ImportRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::import_games::DuckDbImporter;
use kingfisher_duckdb::open_database::open_database;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let command = args.get(1).map(String::as_str).unwrap_or("");
    let result = match command {
        "create" => create(&args),
        "import" => import(&args),
        "check" => check(&args),
        _ => Err("usage: create|import|check ...".to_owned()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn arg(args: &[String], index: usize) -> Result<PathBuf, String> {
    args.get(index)
        .map(PathBuf::from)
        .ok_or_else(|| "missing argument".to_owned())
}

fn create(args: &[String]) -> Result<(), String> {
    let target = arg(args, 2)?;
    DuckDbCreator::new()
        .create_database(
            &CreateDatabaseRequest {
                target,
                title: "Attack".to_owned(),
                description: String::new(),
            },
            &Cancel::new(),
        )
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn import(args: &[String]) -> Result<(), String> {
    let database = arg(args, 2)?;
    let source = arg(args, 3)?;
    let request = ImportRequest {
        database,
        sources: vec![source],
    };
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event {
            eprintln!("{} games", progress.games);
        }
    };
    DuckDbImporter::new()
        .import_games(ImportJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut on_event,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn check(args: &[String]) -> Result<(), String> {
    let path = arg(args, 2)?;
    let outcome = open_database(&path).map_err(|error| error.to_string())?;
    drop(outcome);
    let connection = duckdb::Connection::open(&path).map_err(|error| error.to_string())?;
    let games: i64 = connection
        .query_row("SELECT COUNT(*) FROM games;", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    let positions: i64 = connection
        .query_row("SELECT COUNT(*) FROM positions;", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    println!("games {games} positions {positions}");
    Ok(())
}
