//! Benchmark for the Kingfisher database foundation.
//!
//! Usage: `benchmark_databases [count] [dir] [--details]`.
//! Generates realistic random legal games, imports them and measures import
//! speed, file sizes, peak memory and exact-position lookup time. `--details`
//! adds a per-column size breakdown and alternative layouts.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use duckdb::{AccessMode, Config, Connection, params};
use kingfisher_app::create_database::{CreateDatabasePort, CreateDatabaseRequest};
use kingfisher_app::export_games::ExportGamesPort;
use kingfisher_app::import_games::{
    ImportEvent, ImportGamesPort, ImportJob, ImportRequest, ImportSummary,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::import_games::DuckDbImporter;
use kingfisher_duckdb::store_game;
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Position};

const NAME_POOL: usize = 20_000;
const PLIES: usize = 80;
const TARGET_GAMES_PER_SECOND: f64 = 20_000.0;
const TARGET_BYTES_PER_GAME: f64 = 250.0;
const LOOKUP_PLIES: [usize; 3] = [1, 10, 20];
static EVENTS: [&str; 6] = [
    "Open Championship",
    "Club Championship",
    "Rapid Grand Prix",
    "Team League",
    "Youth Tournament",
    "Online Blitz",
];
static SITES: [&str; 6] = ["Berlin", "Paris", "London", "Madrid", "Vienna", "Oslo"];
static CONTROLS: [&str; 5] = ["60+0", "180+2", "300+3", "600+5", "900+10"];
static RESULTS: [&str; 3] = ["1-0", "0-1", "1/2-1/2"];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }

    fn pick(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next() as usize) % bound
        }
    }
}

struct Lookups {
    hashes: [u32; 3],
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count: usize = args
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1_000_000);
    let dir = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "/tmp/opencode/kf-bench".to_owned()),
    );
    let flags: Vec<String> = args.collect();
    let details = flags.iter().any(|flag| flag == "--details");
    let incremental = flags.iter().any(|flag| flag == "--incremental");
    if let Err(error) = run(count, &dir, details, incremental) {
        eprintln!("benchmark failed: {error}");
        std::process::exit(1);
    }
}

fn run(count: usize, dir: &Path, details: bool, incremental: bool) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let pgn_path = dir.join("games.pgn");
    let add_path = dir.join("add.pgn");
    let db_path = dir.join("benchmark.duckdb");
    for path in [
        &pgn_path,
        &add_path,
        &db_path,
        &db_path.with_extension("duckdb.wal"),
    ] {
        remove_if_exists(path)?;
    }
    let started = Instant::now();
    let lookups = generate_pgn(count, &pgn_path)?;
    let pgn_bytes = fs::metadata(&pgn_path)
        .map_err(|error| error.to_string())?
        .len();
    println!(
        "generated {count} games in {:.2} s ({pgn_bytes} bytes)",
        started.elapsed().as_secs_f64()
    );
    import_benchmark(count, &pgn_path, &db_path)?;
    report_file_size(&db_path, count)?;
    benchmark_export(count, &db_path)?;
    let connection = Connection::open(&db_path).map_err(|error| error.to_string())?;
    print_storage_info(&connection)?;
    drop(connection);
    let baseline = measure_lookups(&db_path, &lookups)?;
    if incremental {
        add_games_benchmark(count, dir, &lookups, &baseline)?;
    }
    if details {
        details_only(&db_path, dir)?;
    }
    remove_if_exists(&pgn_path)?;
    remove_if_exists(&add_path)?;
    remove_if_exists(&db_path)?;
    remove_if_exists(&db_path.with_extension("duckdb.wal"))?;
    Ok(())
}

fn import_benchmark(count: usize, pgn_path: &Path, db_path: &Path) -> Result<(), String> {
    let request = CreateDatabaseRequest {
        target: db_path.to_path_buf(),
        title: "Benchmark".to_owned(),
        description: "Generated games".to_owned(),
    };
    DuckDbCreator::new()
        .create_database(&request, &Cancel::new())
        .map_err(|error| error.to_string())?;
    let import_request = ImportRequest {
        database: db_path.to_path_buf(),
        sources: vec![pgn_path.to_path_buf()],
    };
    let import_start = Instant::now();
    let summary = import_and_print(&import_request)?;
    let elapsed = import_start.elapsed();
    println!(
        "import time {:.2} s ({:.0} games/s), games {}, skipped {}, damaged {}",
        elapsed.as_secs_f64(),
        count as f64 / elapsed.as_secs_f64().max(f64::EPSILON),
        summary.games,
        summary.skipped_games,
        summary.damaged_games
    );
    println!("peak RSS {:.1} MiB", peak_rss_kib() as f64 / 1024.0);
    let rate = count as f64 / elapsed.as_secs_f64().max(f64::EPSILON);
    let target = if rate >= TARGET_GAMES_PER_SECOND {
        "held"
    } else {
        "missed"
    };
    println!("target import >= {TARGET_GAMES_PER_SECOND:.0} games/s: {target} ({rate:.0} games/s)");
    Ok(())
}

fn report_file_size(db_path: &Path, count: usize) -> Result<(), String> {
    let file_size = fs::metadata(db_path)
        .map_err(|error| error.to_string())?
        .len();
    let per_game = file_size as f64 / count.max(1) as f64;
    println!("file size {file_size} bytes ({per_game:.1} bytes/game)");
    let target = if per_game <= TARGET_BYTES_PER_GAME {
        "held"
    } else {
        "missed"
    };
    println!(
        "target size <= {TARGET_BYTES_PER_GAME:.0} bytes/game incl. positions: {target} ({per_game:.1})"
    );
    Ok(())
}

fn benchmark_export(_count: usize, db_path: &Path) -> Result<(), String> {
    let query = kingfisher_app::export_games::ExportQuery {
        database: db_path.to_path_buf(),
        selection: kingfisher_app::export_games::ExportSelection::All,
    };
    let mut bytes = 0_u64;
    let mut games = 0_u64;
    let started = Instant::now();
    let mut write_game = |pgn: &str| {
        bytes = bytes.saturating_add(pgn.len() as u64);
        games = games.saturating_add(1);
        Ok(())
    };
    kingfisher_duckdb::export_games::DuckDbExporter::new()
        .export_games(kingfisher_app::export_games::ExportJob {
            query: &query,
            cancel: &Cancel::new(),
            write_game: &mut write_game,
        })
        .map_err(|error| error.to_string())?;
    let elapsed = started.elapsed().as_secs_f64().max(f64::EPSILON);
    println!(
        "export time {:.2} s ({:.0} games/s), games {}, bytes {}",
        elapsed,
        games as f64 / elapsed,
        games,
        bytes
    );
    Ok(())
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn import_and_print(request: &ImportRequest) -> Result<ImportSummary, String> {
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.games % 100_000 < 4096
            && progress.games > 0
        {
            eprintln!(
                "  progress: {} games, {} bytes, {} damaged",
                progress.games, progress.bytes_read, progress.damaged_games
            );
        }
    };
    DuckDbImporter::new()
        .import_games(ImportJob {
            request,
            cancel: &Cancel::new(),
            on_event: &mut on_event,
        })
        .map_err(|error| error.to_string())
}

struct Generator {
    names: Vec<String>,
    rng: Rng,
    lookup_hashes: [u32; 3],
}

impl Generator {
    fn new() -> Self {
        Self::with_seed(0x1234_5678_9abc_def0)
    }

    fn with_seed(seed: u64) -> Self {
        Self {
            names: (0..NAME_POOL)
                .map(|index| format!("Player {}", index + 1))
                .collect(),
            rng: Rng(seed),
            lookup_hashes: [0_u32; 3],
        }
    }

    fn write_game(&mut self, writer: &mut BufWriter<File>, game: usize) -> Result<(), String> {
        let white_index = self.rng.pick(NAME_POOL);
        let black_index = self.rng.pick(NAME_POOL);
        let white = self.names.get(white_index).cloned().unwrap_or_default();
        let black = self.names.get(black_index).cloned().unwrap_or_default();
        let result = self.choose(&RESULTS);
        let tags = self.tags(&white, &black, result);
        let borrowed: Vec<(&str, &str)> = tags.iter().map(|(k, v)| (*k, v.as_str())).collect();
        write_tags(writer, &borrowed).map_err(|error| error.to_string())?;
        self.play(writer, game)?;
        writeln!(writer, " {result}\n").map_err(|error| error.to_string())
    }

    fn choose(&mut self, choices: &'static [&'static str]) -> &'static str {
        choices
            .get(self.rng.pick(choices.len()))
            .copied()
            .unwrap_or("*")
    }

    fn tags(&mut self, white: &str, black: &str, result: &str) -> Vec<(&'static str, String)> {
        let event = self.choose(&EVENTS);
        let site = self.choose(&SITES);
        let control = self.choose(&CONTROLS);
        let year = 2015 + self.rng.pick(11);
        let month = 1 + self.rng.pick(12);
        let day = 1 + self.rng.pick(28);
        let round = 1 + self.rng.pick(15);
        let white_rating = 1200 + self.rng.pick(1700);
        let black_rating = 1200 + self.rng.pick(1700);
        vec![
            ("Event", event.to_owned()),
            ("Site", site.to_owned()),
            ("Date", format!("{year:04}.{month:02}.{day:02}")),
            ("Round", round.to_string()),
            ("White", white.to_owned()),
            ("Black", black.to_owned()),
            ("Result", result.to_owned()),
            ("WhiteElo", white_rating.to_string()),
            ("BlackElo", black_rating.to_string()),
            ("TimeControl", control.to_owned()),
            ("Termination", "Normal".to_owned()),
        ]
    }

    fn play(&mut self, writer: &mut BufWriter<File>, game: usize) -> Result<(), String> {
        let mut position = Chess::new();
        let mut plies = 0;
        while plies < PLIES {
            let legal = position.legal_moves();
            if legal.is_empty() {
                break;
            }
            let index = self.rng.pick(legal.len());
            let Some(mv) = legal.get(index).copied() else {
                break;
            };
            let san = SanPlus::from_move(position.clone(), mv).to_string();
            let separator = if plies > 0 && plies.is_multiple_of(2) {
                " "
            } else {
                ""
            };
            if plies.is_multiple_of(2) {
                write!(writer, "{separator}{}. {san}", plies / 2 + 1)
                    .map_err(|error| error.to_string())?;
            } else {
                write!(writer, " {san}").map_err(|error| error.to_string())?;
            }
            position.play_unchecked(mv);
            plies += 1;
            if game == 0
                && let Some(slot) = LOOKUP_PLIES.iter().position(|wanted| *wanted == plies)
                && let Some(entry) = self.lookup_hashes.get_mut(slot)
            {
                *entry = store_game::position_hash(&position);
            }
        }
        Ok(())
    }
}

fn generate_pgn(count: usize, path: &Path) -> Result<Lookups, String> {
    let file = File::create(path).map_err(|error| error.to_string())?;
    let mut writer = BufWriter::with_capacity(1024 * 1024, file);
    let mut generator = Generator::new();
    for game in 0..count {
        generator.write_game(&mut writer, game)?;
    }
    writer.flush().map_err(|error| error.to_string())?;
    Ok(Lookups {
        hashes: generator.lookup_hashes,
    })
}

fn write_tags(writer: &mut BufWriter<File>, tags: &[(&str, &str)]) -> std::io::Result<()> {
    for (name, value) in tags {
        writeln!(writer, "[{name} \"{value}\"]")?;
    }
    writeln!(writer)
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

fn print_storage_info(connection: &Connection) -> Result<(), String> {
    let size: String = connection
        .query_row(
            "SELECT database_size FROM pragma_database_size() WHERE database_name = 'benchmark';",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    println!("database size {size}");
    for table in ["games", "positions"] {
        let sql = format!(
            "SELECT column_name, COUNT(*) AS segments, MIN(compression), MAX(compression)
             FROM pragma_storage_info('{table}') GROUP BY column_name ORDER BY MIN(column_id);"
        );
        let mut statement = connection
            .prepare(&sql)
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        for row in rows {
            let (column, segments, first, last) = row.map_err(|error| error.to_string())?;
            println!("  {table}.{column}: {segments} segments, {first}/{last}");
        }
    }
    Ok(())
}

fn measure_lookups(db_path: &Path, lookups: &Lookups) -> Result<Vec<Duration>, String> {
    let mut warm_times = Vec::new();
    for (slot, plies) in LOOKUP_PLIES.iter().enumerate() {
        let Some(&hash) = lookups.hashes.get(slot) else {
            continue;
        };
        let connection = Connection::open(db_path).map_err(|error| error.to_string())?;
        let cold_start = Instant::now();
        let count = lookup_count(&connection, hash)?;
        let cold = cold_start.elapsed();
        let warm_start = Instant::now();
        let mut repeats = 0;
        while repeats < 500 {
            lookup_count(&connection, hash)?;
            repeats += 1;
        }
        let warm = warm_start.elapsed() / repeats;
        println!("lookup after {plies:2} plies: cold {cold:?}, warm {warm:?}, candidates {count}");
        warm_times.push(warm);
        drop(connection);
    }
    Ok(warm_times)
}

fn add_games_benchmark(
    count: usize,
    dir: &Path,
    lookups: &Lookups,
    baseline: &[Duration],
) -> Result<(), String> {
    let added = 1000_usize;
    let add_path = dir.join("add.pgn");
    let db_path = dir.join("benchmark.duckdb");
    generate_added_pgn(added, &add_path)?;
    let request = ImportRequest {
        database: db_path.clone(),
        sources: vec![add_path],
    };
    let start = Instant::now();
    let summary = import_and_print(&request)?;
    let elapsed = start.elapsed();
    println!(
        "incremental import of {added} games into {count}: {:.3} s ({:.0} games/s), new {}, skipped {}",
        elapsed.as_secs_f64(),
        added as f64 / elapsed.as_secs_f64().max(f64::EPSILON),
        summary.games,
        summary.skipped_games
    );
    let after = measure_lookups(&db_path, lookups)?;
    for (before, now) in baseline.iter().zip(after) {
        let ratio = now.as_secs_f64() / before.as_secs_f64().max(f64::EPSILON);
        println!("lookup slowdown after incremental import: {ratio:.2}x ({before:?} -> {now:?})");
    }
    Ok(())
}

fn generate_added_pgn(count: usize, path: &Path) -> Result<(), String> {
    let file = File::create(path).map_err(|error| error.to_string())?;
    let mut writer = BufWriter::with_capacity(1024 * 1024, file);
    let mut generator = Generator::with_seed(0x0fed_cba9_8765_4321);
    for game in 0..count {
        generator.write_game(&mut writer, game)?;
    }
    writer.flush().map_err(|error| error.to_string())?;
    Ok(())
}

fn lookup_count(connection: &Connection, hash: u32) -> Result<i64, String> {
    let mut statement = connection
        .prepare("SELECT COUNT(*) FROM positions WHERE hash = ?;")
        .map_err(|error| error.to_string())?;
    statement
        .query_row(params![hash], |row| row.get(0))
        .map_err(|error| error.to_string())
}

fn details_only(db_path: &Path, dir: &Path) -> Result<(), String> {
    println!("-- size breakdown (single-column copies) --");
    let mut games_sum = 0_u64;
    for column in GAME_COLUMNS {
        let size = measure_column(db_path, dir, "games", column)?;
        games_sum = games_sum.saturating_add(size);
        println!("  games.{column}: {size} bytes");
    }
    let mut positions_sum = 0_u64;
    for column in POSITION_COLUMNS {
        let size = measure_column(db_path, dir, "positions", column)?;
        positions_sum = positions_sum.saturating_add(size);
        println!("  positions.{column}: {size} bytes");
    }
    let games_copy = measure_table(db_path, dir, "games", true)?;
    let positions_copy = measure_table(db_path, dir, "positions", false)?;
    println!("  whole games table copy: {games_copy} bytes (column sum {games_sum})");
    println!("  whole positions table copy: {positions_copy} bytes (column sum {positions_sum})");

    let unsorted = build_unsorted(db_path, dir)?;
    println!("-- alternative: positions ordered by game_id (unsorted by hash) --");
    println!("  file size {unsorted} bytes");
    let shallow = build_shallow(db_path, dir, 40)?;
    println!("-- alternative: positions only up to ply 40 --");
    println!("  file size {shallow} bytes");
    let games_only = measure_table(db_path, dir, "games", true)?;
    println!("-- alternative: games only, no positions table --");
    println!("  file size {games_only} bytes");
    let zstd = build_forced_compression(db_path, dir, "zstd")?;
    println!("-- alternative: positions compressed with forced zstd --");
    println!("  file size {zstd} bytes");
    Ok(())
}

const GAME_COLUMNS: &[&str] = &[
    "id",
    "fingerprint",
    "white",
    "white_rating",
    "white_title",
    "black",
    "black_rating",
    "black_title",
    "event",
    "site",
    "round",
    "date",
    "date_key",
    "result",
    "time_control",
    "ply_count",
    "start_fen",
    "moves",
    "tags",
    "movetext",
];
const POSITION_COLUMNS: &[&str] = &["hash", "game_id", "next_move"];

fn scratch_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = dir.join(format!("scratch-{name}.duckdb"));
    remove_if_exists(&path)?;
    Ok(path)
}

fn measure_column(db_path: &Path, dir: &Path, table: &str, column: &str) -> Result<u64, String> {
    let path = scratch_path(dir, column)?;
    let connection = Connection::open(&path).map_err(|error| error.to_string())?;
    let sql = format!(
        "ATTACH '{source}' AS src (READ_ONLY);
         CREATE TABLE m AS SELECT \"{column}\" FROM src.{table};
         CHECKPOINT; DETACH src;",
        source = sql_path(db_path)
    );
    connection
        .execute_batch(&sql)
        .map_err(|error| error.to_string())?;
    drop(connection);
    let size = fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    remove_if_exists(&path)?;
    Ok(size)
}

fn measure_table(db_path: &Path, dir: &Path, table: &str, with_index: bool) -> Result<u64, String> {
    let path = scratch_path(dir, table)?;
    let connection = Connection::open(&path).map_err(|error| error.to_string())?;
    let index = if with_index && table == "games" {
        "CREATE INDEX games_fingerprint_index ON games(fingerprint);"
    } else {
        ""
    };
    let sql = format!(
        "ATTACH '{source}' AS src (READ_ONLY);
         CREATE TABLE {table} AS SELECT * FROM src.{table};
         {index}
         CHECKPOINT; DETACH src;",
        source = sql_path(db_path)
    );
    connection
        .execute_batch(&sql)
        .map_err(|error| error.to_string())?;
    drop(connection);
    let size = fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    remove_if_exists(&path)?;
    Ok(size)
}

fn build_unsorted(db_path: &Path, dir: &Path) -> Result<u64, String> {
    let path = scratch_path(dir, "unsorted")?;
    let connection = Connection::open(&path).map_err(|error| error.to_string())?;
    let sql = format!(
        "ATTACH '{source}' AS src (READ_ONLY);
         CREATE TABLE games AS SELECT * FROM src.games;
         CREATE INDEX games_fingerprint_index ON games(fingerprint);
         CREATE TABLE positions AS
             SELECT hash, game_id, next_move FROM src.positions ORDER BY game_id;
         CHECKPOINT; DETACH src;",
        source = sql_path(db_path)
    );
    connection
        .execute_batch(&sql)
        .map_err(|error| error.to_string())?;
    drop(connection);
    let size = fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    remove_if_exists(&path)?;
    Ok(size)
}

fn build_forced_compression(db_path: &Path, dir: &Path, kind: &str) -> Result<u64, String> {
    let path = scratch_path(dir, "compressed")?;
    let connection = Connection::open(&path).map_err(|error| error.to_string())?;
    connection
        .execute_batch(&format!("PRAGMA force_compression='{kind}';"))
        .map_err(|error| error.to_string())?;
    let sql = format!(
        "ATTACH '{source}' AS src (READ_ONLY);
         CREATE TABLE games AS SELECT * FROM src.games;
         CREATE INDEX games_fingerprint_index ON games(fingerprint);
         CREATE TABLE positions AS SELECT hash, game_id, next_move FROM src.positions;
         CHECKPOINT; DETACH src;",
        source = sql_path(db_path)
    );
    connection
        .execute_batch(&sql)
        .map_err(|error| error.to_string())?;
    drop(connection);
    let size = fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    remove_if_exists(&path)?;
    Ok(size)
}

fn build_shallow(db_path: &Path, dir: &Path, cutoff: usize) -> Result<u64, String> {
    let path = scratch_path(dir, "shallow")?;
    let target = Connection::open(&path).map_err(|error| error.to_string())?;
    let sql = format!(
        "ATTACH '{source}' AS src (READ_ONLY);
         CREATE TABLE games AS SELECT * FROM src.games;
         CREATE INDEX games_fingerprint_index ON games(fingerprint);
         CREATE TABLE positions (
             hash UINTEGER NOT NULL, game_id UINTEGER NOT NULL, next_move UTINYINT NOT NULL);
         DETACH src;",
        source = sql_path(db_path)
    );
    target
        .execute_batch(&sql)
        .map_err(|error| error.to_string())?;
    let source = open_read_only(db_path)?;
    fill_shallow(&source, &target, cutoff)?;
    target
        .execute_batch(
            "CREATE TABLE sorted AS SELECT * FROM positions ORDER BY hash;
             DROP TABLE positions;
             ALTER TABLE sorted RENAME TO positions;
             CHECKPOINT;",
        )
        .map_err(|error| error.to_string())?;
    drop(target);
    drop(source);
    let size = fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    remove_if_exists(&path)?;
    Ok(size)
}

fn open_read_only(path: &Path) -> Result<Connection, String> {
    let config = Config::default()
        .access_mode(AccessMode::ReadOnly)
        .map_err(|error| error.to_string())?;
    Connection::open_with_flags(path, config).map_err(|error| error.to_string())
}

fn fill_shallow(source: &Connection, target: &Connection, cutoff: usize) -> Result<(), String> {
    {
        let mut appender = target
            .appender("positions")
            .map_err(|error| error.to_string())?;
        let mut statement = source
            .prepare("SELECT id, moves FROM games ORDER BY id;")
            .map_err(|error| error.to_string())?;
        let mut rows = statement.query([]).map_err(|error| error.to_string())?;
        while let Some(row) = rows.next().map_err(|error| error.to_string())? {
            let id: u32 = row.get(0).map_err(|error| error.to_string())?;
            let moves: Vec<u8> = row.get(1).map_err(|error| error.to_string())?;
            append_shallow_positions(&mut appender, id, &moves, cutoff)?;
        }
        appender.flush().map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn append_shallow_positions(
    appender: &mut duckdb::Appender<'_>,
    id: u32,
    moves: &[u8],
    cutoff: usize,
) -> Result<(), String> {
    let mut position = Chess::new();
    let mut ply = 0;
    loop {
        let next = moves.get(ply).copied().unwrap_or(255);
        appender
            .append_row((store_game::position_hash(&position), id, next))
            .map_err(|error| error.to_string())?;
        if ply >= cutoff || ply >= moves.len() {
            break;
        }
        let Some(byte) = moves.get(ply).copied() else {
            break;
        };
        let Some(mv) = position.legal_moves().get(usize::from(byte)).copied() else {
            break;
        };
        position.play_unchecked(mv);
        ply += 1;
    }
    Ok(())
}

fn sql_path(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}
