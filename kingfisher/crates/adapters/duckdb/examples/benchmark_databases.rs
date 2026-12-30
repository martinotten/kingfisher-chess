//! Benchmark for the Kingfisher database with a real PGN file.
//!
//! Usage: `benchmark_databases <games.pgn[.zst|.gz|.bz2]> [work-dir]`.
//! Import targets: at least 20,000 games/s including the position index, at
//! most 550 bytes per game including positions, exact lookup under 20 ms, and
//! importing 1,000 new games into the large database under 1 s.

use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[path = "benchmark_databases/measure_search.rs"]
mod measure_search;

use duckdb::{Connection, params};
use kingfisher_app::create_database::{CreateDatabasePort, CreateDatabaseRequest};
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesPort, ExportJob, ExportQuery, ExportSelection,
};
use kingfisher_app::import_games::{
    ImportEvent, ImportGamesPort, ImportJob, ImportPhase, ImportRequest,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::parse_pgn::{parse_game, split_games};
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::export_games::DuckDbExporter;
use kingfisher_duckdb::import_games::DuckDbImporter;
use kingfisher_duckdb::store_game;
use shakmaty::Position;

const TARGET_GAMES_PER_SECOND: f64 = 20_000.0;
const TARGET_BYTES_PER_GAME: f64 = 550.0;
const TARGET_LOOKUP_MS: f64 = 20.0;
const TARGET_INCREMENTAL_SECONDS: f64 = 1.0;
const ADDED_GAMES: usize = 1_000;

fn main() {
    let mut args = std::env::args().skip(1);
    let source = PathBuf::from(args.next().unwrap_or_else(|| {
        eprintln!("usage: benchmark_databases <games.pgn[.zst|.gz|.bz2]> [work-dir]");
        std::process::exit(2);
    }));
    let dir = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "/tmp/opencode/kf-database-bench".to_owned()),
    );
    if let Err(error) = run(&source, &dir) {
        eprintln!("benchmark failed: {error}");
        std::process::exit(1);
    }
}

fn run(source: &Path, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let db = dir.join("benchmark.duckdb");
    remove_if_exists(&db)?;
    remove_if_exists(&db.with_extension("duckdb.wal"))?;
    create_database(&db)?;
    let summary = import(&db, source)?;
    let games = summary.games;
    let rate = games as f64 / summary.elapsed.as_secs_f64().max(f64::EPSILON);
    println!(
        "imported {games} games in {:?} ({rate:.0} games/s)",
        summary.elapsed
    );
    let file_size = fs::metadata(&db).map_err(|error| error.to_string())?.len();
    let per_game = file_size as f64 / games.max(1) as f64;
    println!("file size {file_size} bytes ({per_game:.1} bytes/game including positions)");
    println!("peak RSS {:.1} MiB", peak_rss_kib() as f64 / 1024.0);
    report_target(
        "import games/s >= 20000",
        rate >= TARGET_GAMES_PER_SECOND,
        &format!("{rate:.0}"),
    );
    report_target(
        "bytes/game <= 550",
        per_game <= TARGET_BYTES_PER_GAME,
        &format!("{per_game:.1}"),
    );
    let lookup = measure_lookup(&db)?;
    println!(
        "exact position lookup: cold {:.2} ms, warm {:.3} ms, candidates {}",
        lookup.cold_ms, lookup.warm_ms, lookup.candidates
    );
    report_target(
        "exact lookup < 20 ms",
        lookup.cold_ms < TARGET_LOOKUP_MS,
        &format!(
            "{:.2} ms cold, {:.3} ms warm",
            lookup.cold_ms, lookup.warm_ms
        ),
    );
    reset_peak_rss();
    measure_search::run(&db)?;
    incremental(source, dir, &db, games)
}

fn incremental(source: &Path, dir: &Path, db: &Path, games: u64) -> Result<(), String> {
    let added = dir.join("added.pgn");
    write_added_games(source, &added, ADDED_GAMES)?;
    let before = count(db, "games")?;
    let started = Instant::now();
    let second = import(db, &added)?;
    let elapsed = started.elapsed();
    let after = count(db, "games")?;
    println!(
        "incremental {} new games in {elapsed:?} ({:.0} games/s), count {before} -> {after}",
        second.games,
        second.games as f64 / elapsed.as_secs_f64().max(f64::EPSILON)
    );
    report_target(
        "1000 new games < 1 s",
        elapsed.as_secs_f64() < TARGET_INCREMENTAL_SECONDS,
        &format!("{elapsed:?}"),
    );
    let export = benchmark_export(db)?;
    println!(
        "export {games} games in {export:?} ({:.0} games/s)",
        games as f64 / export.as_secs_f64().max(f64::EPSILON)
    );
    Ok(())
}

struct ImportRun {
    games: u64,
    elapsed: std::time::Duration,
}

fn create_database(db: &Path) -> Result<(), String> {
    DuckDbCreator::new()
        .create_database(
            &CreateDatabaseRequest {
                target: db.to_path_buf(),
                title: "Benchmark".into(),
                description: "Real PGN".into(),
            },
            &Cancel::new(),
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn import(db: &Path, source: &Path) -> Result<ImportRun, String> {
    let request = ImportRequest {
        database: db.to_path_buf(),
        sources: vec![source.to_path_buf()],
    };
    let started = Instant::now();
    let mut sorting_at = None;
    let mut games = 0_u64;
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event {
            games = progress.games;
            if progress.phase == ImportPhase::Sorting && sorting_at.is_none() {
                sorting_at = Some(started.elapsed());
            }
        }
    };
    let summary = DuckDbImporter::new()
        .import_games(ImportJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut on_event,
        })
        .map_err(|error| error.to_string())?;
    let elapsed = started.elapsed();
    if let Some(reading) = sorting_at {
        println!(
            "phases: reading {reading:?}, index building {:?}",
            elapsed.saturating_sub(reading)
        );
    }
    Ok(ImportRun {
        games: if summary.games > 0 {
            summary.games
        } else {
            games
        },
        elapsed,
    })
}

struct Lookup {
    cold_ms: f64,
    warm_ms: f64,
    candidates: i64,
}

fn measure_lookup(db: &Path) -> Result<Lookup, String> {
    let tree = parse_game(
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Nb8 10. d4 Nbd7 *",
    )
    .tree;
    let id = tree
        .main_line()
        .last()
        .ok_or_else(|| "benchmark position missing".to_owned())?;
    let node = tree
        .node(id)
        .ok_or_else(|| "benchmark node missing".to_owned())?;
    let hash = store_game::position_hash(node.position());
    let connection = Connection::open(db).map_err(|error| error.to_string())?;
    let cold_started = Instant::now();
    let candidates = query_hash(&connection, hash)?;
    let cold_ms = cold_started.elapsed().as_secs_f64() * 1000.0;
    let warm_started = Instant::now();
    let repeats = 200;
    for _ in 0..repeats {
        query_hash(&connection, hash)?;
    }
    let warm_ms = warm_started.elapsed().as_secs_f64() * 1000.0 / repeats as f64;
    let _ = node.position().legal_moves();
    Ok(Lookup {
        cold_ms,
        warm_ms,
        candidates,
    })
}

fn query_hash(connection: &Connection, hash: u32) -> Result<i64, String> {
    let mut statement = connection
        .prepare("SELECT COUNT(*) FROM positions WHERE hash = ?;")
        .map_err(|error| error.to_string())?;
    statement
        .query_row(params![hash], |row| row.get(0))
        .map_err(|error| error.to_string())
}

fn benchmark_export(db: &Path) -> Result<std::time::Duration, String> {
    let query = ExportQuery {
        database: db.to_path_buf(),
        selection: ExportSelection::All,
    };
    let started = Instant::now();
    let mut write_game = |_pgn: &str| -> Result<(), ExportGamesError> { Ok(()) };
    DuckDbExporter::new()
        .export_games(ExportJob {
            query: &query,
            cancel: &Cancel::new(),
            write_game: &mut write_game,
        })
        .map_err(|error| error.to_string())?;
    Ok(started.elapsed())
}

fn write_added_games(source: &Path, target: &Path, count: usize) -> Result<(), String> {
    let mut reader: Box<dyn Read> = match source.extension().and_then(|ext| ext.to_str()) {
        Some("zst") => Box::new(
            zstd::stream::read::Decoder::new(File::open(source).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?,
        ),
        Some("gz") => Box::new(flate2::read::MultiGzDecoder::new(
            File::open(source).map_err(|e| e.to_string())?,
        )),
        Some("bz2") => Box::new(bzip2::read::MultiBzDecoder::new(
            File::open(source).map_err(|e| e.to_string())?,
        )),
        _ => Box::new(File::open(source).map_err(|e| e.to_string())?),
    };
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(buffer.get(..read).unwrap_or_default());
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let ranges = split_games(text);
        if ranges.len() > count {
            let file = File::create(target).map_err(|e| e.to_string())?;
            let mut writer = BufWriter::new(file);
            for range in ranges.iter().take(count) {
                let game = text.get(range.clone()).ok_or("bad game range")?;
                writeln!(writer, "[Benchmark \"add\"]").map_err(|e| e.to_string())?;
                writeln!(writer, "{game}\n").map_err(|e| e.to_string())?;
            }
            writer.flush().map_err(|e| e.to_string())?;
            return Ok(());
        }
    }
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let ranges = split_games(&text);
    let file = File::create(target).map_err(|e| e.to_string())?;
    let mut writer = BufWriter::new(file);
    for range in ranges.iter().take(count) {
        let game = text.get(range.clone()).ok_or("bad game range")?;
        writeln!(writer, "[Benchmark \"add\"]").map_err(|e| e.to_string())?;
        writeln!(writer, "{game}\n").map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn count(db: &Path, table: &str) -> Result<i64, String> {
    let connection = Connection::open(db).map_err(|e| e.to_string())?;
    connection
        .query_row(&format!("SELECT COUNT(*) FROM {table};"), [], |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())
}

fn reset_peak_rss() {
    if let Err(error) = fs::write("/proc/self/clear_refs", "5") {
        println!("could not reset peak RSS: {error}");
    }
}

fn peak_rss_kib() -> u64 {
    let text = fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:")
            && let Some(value) = rest.split_whitespace().next()
            && let Ok(kib) = value.parse()
        {
            return kib;
        }
    }
    0
}

fn report_target(name: &str, held: bool, value: &str) {
    println!(
        "target {name}: {} ({value})",
        if held { "held" } else { "missed" }
    );
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}
