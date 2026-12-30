//! Search and explore targets on the imported database.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use kingfisher_app::explore_position::{
    ExplorePositionJob, ExplorePositionPort, ExplorePositionRequest,
};
use kingfisher_app::filter_games::{
    BoardCondition, BoardRule, CapturedPiece, GameFilter, Step, StepRelation,
};
use kingfisher_app::find_games::{
    FindGamesEvent, FindGamesJob, FindGamesPort, FindGamesProgress, FindGamesRequest, GameOrder,
    GameSort, SortDirection,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_duckdb::explore_position::DuckDbExplorer;
use kingfisher_duckdb::find_games::DuckDbFinder;
use shakmaty::Chess;

use super::report_target;

const PAGE_MS: f64 = 100.0;
const START_MS: f64 = 300.0;
const AFTER_TEN_MS: f64 = 50.0;
const CONDITION_SECONDS: f64 = 5.0;
const FIRST_HIT_MS: f64 = 300.0;
const CANCEL_MS: f64 = 100.0;

pub(super) fn run(db: &Path) -> Result<(), String> {
    measure_filter_page(db)?;
    measure_explore(db)?;
    measure_condition(db)?;
    measure_cancel(db)?;
    let peak_mib = super::peak_rss_kib() as f64 / 1024.0;
    println!("peak RSS after searches {peak_mib:.1} MiB");
    report_target(
        "search memory < 500 MiB",
        peak_mib < 500.0,
        &format!("{peak_mib:.1} MiB"),
    );
    Ok(())
}

fn measure_filter_page(db: &Path) -> Result<(), String> {
    let request = filter_request(db);
    let started = Instant::now();
    let mut page_ms = None;
    let mut count_ms = None;
    let result = DuckDbFinder::new()
        .find_games(FindGamesJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut |event| record_page_times(&event, started, &mut page_ms, &mut count_ms),
        })
        .map_err(|error| error.to_string())?;
    let page_ms = page_ms.ok_or_else(|| "filter page emitted no hits".to_owned())?;
    let count_ms = count_ms.ok_or_else(|| "filter page emitted no count".to_owned())?;
    println!(
        "filter page: {:.1} ms ({} rows), count {:.1} ms, total {}",
        page_ms.as_secs_f64() * 1000.0,
        result.returned,
        count_ms.as_secs_f64() * 1000.0,
        result.total
    );
    report_target(
        "filter page < 100 ms",
        page_ms.as_secs_f64() * 1000.0 < PAGE_MS,
        &format!("{:.1} ms", page_ms.as_secs_f64() * 1000.0),
    );
    Ok(())
}

fn filter_request(db: &Path) -> FindGamesRequest {
    FindGamesRequest {
        database: db.to_path_buf(),
        filter: GameFilter {
            result: Some(Outcome::Draw),
            min_plies: Some(20),
            max_plies: Some(120),
            ..GameFilter::default()
        },
        condition: None,
        order: GameOrder {
            sort: GameSort::Date,
            direction: SortDirection::Descending,
        },
        after: None,
        limit: 100,
    }
}

fn record_page_times(
    event: &FindGamesEvent,
    started: Instant,
    page_ms: &mut Option<Duration>,
    count_ms: &mut Option<Duration>,
) {
    match event {
        FindGamesEvent::Hits(_) if page_ms.is_none() => *page_ms = Some(started.elapsed()),
        FindGamesEvent::Count(_) if count_ms.is_none() => *count_ms = Some(started.elapsed()),
        _ => {}
    }
}

fn measure_explore(db: &Path) -> Result<(), String> {
    let start_ms = explore_once(db, Chess::new(), "start position")?;
    report_target(
        "start position stats < 300 ms",
        start_ms < START_MS,
        &format!("{start_ms:.1} ms"),
    );
    let after_ten = ten_move_position()?;
    let after_ms = explore_once(db, after_ten, "position after ten moves")?;
    report_target(
        "stats after ten moves < 50 ms",
        after_ms < AFTER_TEN_MS,
        &format!("{after_ms:.1} ms"),
    );
    Ok(())
}

fn ten_move_position() -> Result<Chess, String> {
    let tree = parse_game(
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Nb8 10. d4 Nbd7 *",
    )
    .tree;
    let last = tree
        .main_line()
        .last()
        .ok_or_else(|| "ten move line has no moves".to_owned())?;
    tree.node(last)
        .map(|node| node.position().clone())
        .ok_or_else(|| "ten move position missing".to_owned())
}

fn explore_once(db: &Path, position: Chess, label: &str) -> Result<f64, String> {
    let request = ExplorePositionRequest {
        database: db.to_path_buf(),
        position,
        filter: GameFilter::default(),
    };
    let started = Instant::now();
    let stats = DuckDbExplorer::new()
        .explore_position(ExplorePositionJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .map_err(|error| error.to_string())?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "{label}: {elapsed:.1} ms, total {}, moves {}",
        stats.total,
        stats.moves.len()
    );
    Ok(elapsed)
}

fn measure_condition(db: &Path) -> Result<(), String> {
    let request = condition_request(db);
    let started = Instant::now();
    let mut first_hit = None;
    let mut progress_seen = false;
    let result = DuckDbFinder::new()
        .find_games(FindGamesJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut |event| {
                record_condition_event(&event, started, &mut first_hit, &mut progress_seen)
            },
        })
        .map_err(|error| error.to_string())?;
    let elapsed = started.elapsed();
    let first = first_hit.ok_or_else(|| "condition emitted no hits".to_owned())?;
    println!(
        "condition over all games: {:.0} ms, first hits {:.1} ms, matched {}, progress {}",
        elapsed.as_secs_f64() * 1000.0,
        first.as_secs_f64() * 1000.0,
        result.total,
        progress_seen
    );
    report_target(
        "condition over all games < 5 s",
        elapsed.as_secs_f64() < CONDITION_SECONDS,
        &format!("{:.3} s", elapsed.as_secs_f64()),
    );
    report_target(
        "condition first hits < 300 ms",
        first.as_secs_f64() * 1000.0 < FIRST_HIT_MS,
        &format!("{:.1} ms", first.as_secs_f64() * 1000.0),
    );
    report_target(
        "condition reports progress",
        progress_seen,
        &format!("{progress_seen}"),
    );
    Ok(())
}

fn record_condition_event(
    event: &FindGamesEvent,
    started: Instant,
    first_hit: &mut Option<Duration>,
    progress_seen: &mut bool,
) {
    match event {
        FindGamesEvent::Hits(rows) if !rows.is_empty() && first_hit.is_none() => {
            *first_hit = Some(started.elapsed());
        }
        FindGamesEvent::Progress(FindGamesProgress { .. }) => *progress_seen = true,
        _ => {}
    }
}

fn condition_request(db: &Path) -> FindGamesRequest {
    FindGamesRequest {
        database: db.to_path_buf(),
        filter: GameFilter::default(),
        condition: Some(capture_condition()),
        order: GameOrder::default(),
        after: None,
        limit: 100,
    }
}

fn capture_condition() -> BoardCondition {
    BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![BoardRule::PieceCaptured(CapturedPiece::Any)],
        }],
    }
}

fn measure_cancel(db: &Path) -> Result<(), String> {
    let request = condition_request(db);
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    let (sender, receiver) = mpsc::sync_channel(1);
    let handle = std::thread::spawn(move || {
        let mut sent = false;
        DuckDbFinder::new().find_games(FindGamesJob {
            request: &request,
            cancel: &worker_cancel,
            on_event: &mut |event| {
                if !sent && matches!(event, FindGamesEvent::Progress(_)) {
                    sent = true;
                    let _ignored = sender.send(());
                }
            },
        })
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "condition search did not report progress".to_owned())?;
    let started = Instant::now();
    cancel.cancel();
    let result = handle
        .join()
        .map_err(|_| "condition thread panicked".to_owned())?;
    let latency = started.elapsed();
    let cancelled = matches!(
        result,
        Err(kingfisher_app::find_games::FindGamesError::Cancelled)
    );
    println!(
        "cancel latency: {:.1} ms, cancelled {}",
        latency.as_secs_f64() * 1000.0,
        cancelled
    );
    report_target(
        "cancel < 100 ms",
        cancelled && latency.as_secs_f64() * 1000.0 < CANCEL_MS,
        &format!("{:.1} ms", latency.as_secs_f64() * 1000.0),
    );
    Ok(())
}
