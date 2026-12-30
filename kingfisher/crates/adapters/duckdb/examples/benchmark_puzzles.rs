//! Local benchmark for puzzle import, lookup, filtering, memory and session size.
//!
//! Usage: `benchmark_puzzles [puzzle-count] [work-dir]`, defaulting to
//! 5,000,000 puzzles. Real legal puzzle lines are derived from a base set and
//! written as a Lichess-shaped CSV; nothing is downloaded.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kingfisher_app::import_puzzles::{ImportEvent, ImportJob, ImportPuzzlesPort, ImportRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{
    NextPuzzleAnswer, NextPuzzleQuery, PuzzleDatabasePort, PuzzleFilter, PuzzleId, PuzzleOutcome,
    PuzzleSession, PuzzleSessionPort, PuzzleSettings, Rating, RatingRange, SessionSnapshot,
    SessionWriter, SolvePuzzles, SolvePuzzlesError, encode_session,
};
use kingfisher_duckdb::import_puzzles::DuckDbPuzzleImporter;
use kingfisher_duckdb::solve_puzzles::DuckDbPuzzleDatabase;

const TARGET_PUZZLES: usize = 5_000_000;
const TARGET_IMPORT_SECONDS: f64 = 90.0;
const TARGET_NEXT_MS: f64 = 50.0;
const TARGET_FILTER_MS: f64 = 200.0;
const TARGET_MEMORY_MIB: f64 = 500.0;
const NEXT_SAMPLES: usize = 200;

const BASE_LINES: &[(&str, &str, &str)] = &[
    (
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "f2f3 e7e5 g2g4 d8h4",
        "mate mateIn2 short",
    ),
    (
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "e2e4 e7e5 f1c4 b8c6 d1h5 g8f6 h5f7",
        "mate mateIn1 opening",
    ),
    (
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "d2d4 d7d5 c2c4 e7e6 b1c3 g8f6",
        "opening quietMove",
    ),
    (
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6",
        "opening sacrifice",
    ),
    (
        "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
        "e1g1 e8e7",
        "castling endgame",
    ),
    (
        "8/P6k/8/8/8/8/p6K/8 w - - 0 1",
        "a7a8q a2a1n",
        "promotion underPromotion endgame",
    ),
    (
        "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
        "d4e3 g1f3",
        "enPassant opening",
    ),
    (
        "7k/5ppp/8/8/8/8/5PPP/R1Q3K1 b - - 0 1",
        "f7f6 a1a8",
        "mate backRankMate mateIn1",
    ),
    (
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
        "e7e5 g1f3",
        "opening quietMove",
    ),
    (
        "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3",
        "f1b5 a7a6",
        "opening pin",
    ),
];

#[derive(Default)]
struct MemorySession {
    files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
}

impl PuzzleSessionPort for MemorySession {
    fn read_session(&self, database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
        Ok(self.lock().get(database).cloned())
    }

    fn quarantine_session(&self, database: &Path) -> Result<PathBuf, SolvePuzzlesError> {
        self.lock().remove(database);
        Ok(PathBuf::from(format!("{}.backup", database.display())))
    }

    fn write_session(&self, database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError> {
        self.lock().insert(database.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        self.lock().remove(database);
        Ok(())
    }
}

impl MemorySession {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<PathBuf, Vec<u8>>> {
        self.files.lock().unwrap_or_else(|error| error.into_inner())
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count = args
        .next()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(TARGET_PUZZLES);
    let dir = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "/tmp/opencode/kf-solve-puzzles-puzzle-bench".to_owned()),
    );
    if let Err(error) = run(count, &dir) {
        eprintln!("benchmark failed: {error}");
        std::process::exit(1);
    }
}

fn run(count: usize, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    validate_base_lines()?;
    let source = dir.join("puzzles.csv");
    let db = dir.join("puzzles.duckdb");
    remove_if_exists(&db)?;
    remove_if_exists(&PathBuf::from(format!("{}.wal", db.display())))?;
    let generated = Instant::now();
    write_csv(&source, count)?;
    println!(
        "generated {count} puzzles in {:?} ({} MiB)",
        generated.elapsed(),
        fs::metadata(&source).map(|m| m.len()).unwrap_or(0) / (1024 * 1024)
    );
    report_import(&db, &source, count)?;
    println!(
        "idle before first filter: VmHWM {} MiB, VmRSS {} MiB",
        peak_rss_kib() as f64 / 1024.0,
        status_kib("VmRSS:") as f64 / 1024.0
    );
    report_next(&db)?;
    println!(
        "after widest first next: VmHWM {} MiB, VmRSS {} MiB",
        peak_rss_kib() as f64 / 1024.0,
        status_kib("VmRSS:") as f64 / 1024.0
    );
    report_filter_change(&db)?;
    report_session_size()?;
    let rss_mib = peak_rss_kib() as f64 / 1024.0;
    println!("peak RSS {rss_mib:.1} MiB");
    report(
        "memory < 500 MiB",
        rss_mib < TARGET_MEMORY_MIB,
        &format!("{rss_mib:.1} MiB"),
    );
    Ok(())
}

fn validate_base_lines() -> Result<(), String> {
    for (fen, moves, _) in BASE_LINES {
        kingfisher_domain::solve_puzzles::PuzzleLine::parse(fen, moves)
            .map_err(|error| format!("base puzzle is illegal: {error}"))?;
    }
    Ok(())
}

fn write_csv(path: &Path, count: usize) -> Result<(), String> {
    let file = File::create(path).map_err(|error| error.to_string())?;
    let mut out = BufWriter::with_capacity(1 << 20, file);
    writeln!(
        out,
        "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags"
    )
    .map_err(|error| error.to_string())?;
    let extra_themes = [
        "fork",
        "pin",
        "sacrifice",
        "endgame",
        "advantage",
        "quietMove",
    ];
    for index in 0..count {
        let Some(base) = BASE_LINES.get(index % BASE_LINES.len()).copied() else {
            return Err("the base puzzle list is empty".to_owned());
        };
        let mut fen = base
            .0
            .split_whitespace()
            .take(4)
            .collect::<Vec<_>>()
            .join(" ");
        fen.push_str(&format!(" 0 {}", 1 + index));
        let hash = (index as u64)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let rating = 800 + ((hash >> 33) % 2000) as u16;
        let popularity = 20 + (hash % 81) as i32;
        let nb_plays = 100 + (hash >> 16) as u32 % 900_000;
        let extra = extra_themes
            .get((index / BASE_LINES.len()) % extra_themes.len())
            .copied()
            .unwrap_or("tactics");
        let id = base36(index);
        writeln!(
            out,
            "{id},{fen},{},{rating},50,{popularity},{nb_plays},{} {extra},https://lichess.org/{id},opening",
            base.1, base.2
        )
        .map_err(|error| error.to_string())?;
    }
    out.flush().map_err(|error| error.to_string())
}

fn base36(mut value: usize) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = [b'0'; 5];
    for slot in out.iter_mut().rev() {
        *slot = DIGITS.get(value % 36).copied().unwrap_or(b'0');
        value /= 36;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn report_import(db: &Path, source: &Path, count: usize) -> Result<(), String> {
    let import_time = import(source, db, count)?;
    let rate = count as f64 / import_time.as_secs_f64().max(f64::EPSILON);
    let size = fs::metadata(db).map_err(|error| error.to_string())?.len();
    let per_puzzle = size as f64 / count.max(1) as f64;
    println!(
        "imported {count} puzzles in {import_time:?} ({rate:.0} puzzles/s), file {size} bytes ({per_puzzle:.1} bytes/puzzle)"
    );
    report(
        "import < 90 s",
        import_time.as_secs_f64() < TARGET_IMPORT_SECONDS,
        &format!("{import_time:?}"),
    );
    Ok(())
}

fn import(source: &Path, target: &Path, count: usize) -> Result<Duration, String> {
    let request = ImportRequest {
        source: source.to_path_buf(),
        target: target.to_path_buf(),
    };
    let started = Instant::now();
    let mut last = 0_u64;
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && progress.puzzles / 1_000_000 > last / 1_000_000
        {
            last = progress.puzzles;
            println!(
                "  progress {}/{} puzzles in {:?}",
                progress.puzzles,
                count,
                started.elapsed()
            );
        }
    };
    let summary = DuckDbPuzzleImporter::new()
        .import_puzzles(ImportJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut on_event,
        })
        .map_err(|error| error.to_string())?;
    if summary.puzzles != count as u64 || summary.invalid_lines > 0 {
        return Err(format!(
            "imported {} puzzles with {} invalid lines",
            summary.puzzles, summary.invalid_lines
        ));
    }
    Ok(started.elapsed())
}

struct NextStats {
    p50: f64,
    p95: f64,
    max: f64,
}

fn report_next(db: &Path) -> Result<(), String> {
    let cancel = Cancel::new();
    let port = DuckDbPuzzleDatabase::new();
    let started = Instant::now();
    let opened = port.open(db, &cancel).map_err(|error| error.to_string())?;
    let open_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("open database: {open_ms:.2} ms");
    let empty = BTreeSet::new();
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(0),
        max: Rating::new(4000),
    });
    report_default_next(&opened.handle, &filter, &empty)?;
    report_answered_next(&opened.handle, &cancel)?;
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    reason = "one benchmark report keeps measurement steps together"
)]
fn report_default_next(
    handle: &Arc<dyn kingfisher_app::solve_puzzles::PuzzleDatabaseHandle>,
    filter: &PuzzleFilter,
    empty: &BTreeSet<PuzzleId>,
) -> Result<(), String> {
    let started = Instant::now();
    let mut cursor = fetch_cursor(
        handle,
        NextPuzzleQuery {
            filter,
            seed: 42,
            cursor: 0,
            exclude: empty,
        },
    )?;
    let cold_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("first puzzle with widest filter (cold match list): {cold_ms:.2} ms");
    report(
        "first puzzle widest filter < 500 ms",
        cold_ms < 500.0,
        &format!("{cold_ms:.2} ms"),
    );
    let mut samples = Vec::with_capacity(NEXT_SAMPLES);
    for _ in 0..NEXT_SAMPLES {
        let started = Instant::now();
        cursor = fetch_cursor(
            handle,
            NextPuzzleQuery {
                filter,
                seed: 42,
                cursor,
                exclude: empty,
            },
        )?;
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    let stats = NextStats {
        p50: samples.get(samples.len() / 2).copied().unwrap_or(0.0),
        p95: samples
            .get(samples.len() * 95 / 100)
            .copied()
            .unwrap_or(0.0),
        max: samples.last().copied().unwrap_or(0.0),
    };
    println!(
        "next puzzle with 0 answered: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        stats.p50, stats.p95, stats.max
    );
    report(
        "next puzzle < 50 ms",
        stats.p95 < TARGET_NEXT_MS,
        &format!(
            "p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
            stats.p50, stats.p95, stats.max
        ),
    );
    Ok(())
}

fn report_answered_next(
    handle: &Arc<dyn kingfisher_app::solve_puzzles::PuzzleDatabaseHandle>,
    cancel: &Cancel,
) -> Result<(), String> {
    let empty = BTreeSet::new();
    let all = PuzzleFilter::new(RatingRange {
        min: Rating::new(0),
        max: Rating::new(4000),
    });
    let _ = fetch_cursor(
        handle,
        NextPuzzleQuery {
            filter: &all,
            seed: 42,
            cursor: 0,
            exclude: &empty,
        },
    )?;
    let mut answered = BTreeSet::new();
    for cursor in 0..5_000_u64 {
        let index = shuffle_index(cursor, TARGET_PUZZLES as u64, 42) as usize;
        answered.insert(PuzzleId::new(base36(index)));
    }
    let started = Instant::now();
    let answer = handle
        .next_puzzle(
            NextPuzzleQuery {
                filter: &all,
                seed: 42,
                cursor: 0,
                exclude: &answered,
            },
            cancel,
        )
        .map_err(|error| error.to_string())?;
    let answered_ms = started.elapsed().as_secs_f64() * 1000.0;
    if !matches!(answer, NextPuzzleAnswer::Puzzle(_)) {
        return Err("all benchmark puzzles were excluded".to_owned());
    }
    println!("next puzzle with 5,000 answered (progressive restart): {answered_ms:.2} ms");
    report(
        "next with 5,000 answered < 100 ms",
        answered_ms < 100.0,
        &format!("{answered_ms:.2} ms"),
    );
    Ok(())
}

fn fetch_cursor(
    handle: &Arc<dyn kingfisher_app::solve_puzzles::PuzzleDatabaseHandle>,
    query: NextPuzzleQuery<'_>,
) -> Result<u64, String> {
    match handle
        .next_puzzle(query, &Cancel::new())
        .map_err(|error| error.to_string())?
    {
        NextPuzzleAnswer::Puzzle(next) => Ok(next.next_cursor),
        NextPuzzleAnswer::Exhausted { .. } => Err("no benchmark puzzle matched".to_owned()),
    }
}

fn shuffle_index(cursor: u64, total: u64, seed: u64) -> u64 {
    if total <= 1 {
        return 0;
    }
    let needed = u64::BITS - (total - 1).leading_zeros();
    let bits = (needed + (needed & 1)).min(62);
    let half = bits / 2;
    let mask = (1_u64 << half.min(63)) - 1;
    let mut value = cursor % total;
    loop {
        let mut left = (value >> half) & mask;
        let mut right = value & mask;
        for round in 0..4_u32 {
            let input = right ^ seed ^ u64::from(round).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mixed = mix(input);
            let next_left = right;
            let next_right = left ^ (mixed & mask);
            left = next_left & mask;
            right = next_right & mask;
        }
        value = (left << half) | right;
        if value < total {
            return value;
        }
    }
}

fn mix(input: u64) -> u64 {
    let mut value = input.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn flow_next(flow: &mut SolvePuzzles, now: Duration) -> Result<(), String> {
    let request = flow.request_next().map_err(|error| error.to_string())?;
    let result = request.run(&Cancel::new());
    flow.apply_next_result(result, now)
        .map_err(|error| error.to_string())?;
    Ok(())
}

struct FilterChange {
    apply_ms: f64,
    next_ms: f64,
    total_ms: f64,
}

fn report_filter_change(db: &Path) -> Result<(), String> {
    let mut flow = SolvePuzzles::new(
        Arc::new(DuckDbPuzzleDatabase::new()),
        Arc::new(MemorySession::default()),
    );
    let open = flow.request_open(db, 7).run(&Cancel::new());
    flow.apply_open_result(open)
        .map_err(|error| error.to_string())?;
    let settings = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1400),
            max: Rating::new(1600),
        },
        ..PuzzleSettings::default()
    };
    flow.set_settings(settings, Duration::ZERO)
        .map_err(|error| error.to_string())?;
    flow_next(&mut flow, Duration::ZERO)?;
    let new_filter = PuzzleFilter {
        range: RatingRange {
            min: Rating::new(1600),
            max: Rating::new(1900),
        },
        themes: vec!["mate".to_owned()],
    };
    let started = Instant::now();
    flow.apply_filter(new_filter, Duration::ZERO)
        .map_err(|error| error.to_string())?;
    let apply_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    flow_next(&mut flow, Duration::ZERO)?;
    let next_ms = started.elapsed().as_secs_f64() * 1000.0;
    let change = FilterChange {
        apply_ms,
        next_ms,
        total_ms: apply_ms + next_ms,
    };
    println!(
        "filter change: apply {:.2} ms + first next {:.2} ms = {:.2} ms",
        change.apply_ms, change.next_ms, change.total_ms
    );
    report(
        "filter change < 200 ms",
        change.total_ms < TARGET_FILTER_MS,
        &format!("{:.2} ms", change.total_ms),
    );
    Ok(())
}

fn report_session_size() -> Result<(), String> {
    let mut results = BTreeMap::new();
    for index in 0..50_000_u32 {
        let outcome = match index % 3 {
            0 => PuzzleOutcome::Solved,
            1 => PuzzleOutcome::SolvedWithHelp,
            _ => PuzzleOutcome::Failed,
        };
        results.insert(PuzzleId::new(base36(index as usize)), outcome);
    }
    let session = PuzzleSession::with_results(PuzzleFilter::default(), 1, results);
    let started = Instant::now();
    let bytes = encode_session(&session).map_err(|error| error.to_string())?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "session with 50,000 results: {} bytes, {elapsed:.2} ms compact encode",
        bytes.len()
    );
    let sessions = Arc::new(MemorySession::default());
    let database = PathBuf::from("/tmp/benchmark-session.duckdb");
    let mut writer = SessionWriter::new();
    writer.changed(Some(Duration::ZERO));
    let started = Instant::now();
    let request = writer
        .take_flush_request(SessionSnapshot {
            session: &session,
            database: &database,
            sessions: Arc::clone(&sessions) as Arc<dyn PuzzleSessionPort>,
            memory_only: false,
        })
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "no session write request".to_owned())?;
    let result = request.run();
    writer
        .take_result(result)
        .map_err(|error| error.to_string())?;
    let write_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("write session with 50,000 results: {write_ms:.2} ms");
    Ok(())
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn peak_rss_kib() -> u64 {
    status_kib("VmHWM:")
}

fn status_kib(name: &str) -> u64 {
    let text = fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(name)
            && let Some(value) = rest.split_whitespace().next()
            && let Ok(kib) = value.parse()
        {
            return kib;
        }
    }
    0
}

fn report(name: &str, held: bool, value: &str) {
    println!(
        "target {name}: {} ({value})",
        if held { "held" } else { "missed" }
    );
}
