//! Search and explore targets on the imported database.

#[path = "measure_search/condition.rs"]
mod condition;
#[path = "measure_search/exact.rs"]
mod exact;
#[path = "measure_search/explore.rs"]
mod explore;
#[path = "measure_search/filter_page.rs"]
mod filter_page;
#[path = "measure_search/player_text.rs"]
mod player_text;

use std::path::Path;
use std::time::{Duration, Instant};

use kingfisher_app::filter_games::{
    BoardCondition, BoardRule, CapturedPiece, GameFilter, Step, StepRelation,
};
use kingfisher_app::find_games::{
    FindGamesEvent, FindGamesJob, FindGamesPort, FindGamesRequest, GameCursor, GameOrder,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::find_games::DuckDbFinder;

use super::report_target;

const PAGE_MS: f64 = 100.0;
const START_MS: f64 = 300.0;
const AFTER_TEN_MS: f64 = 50.0;
const EXACT_TEN_MS: f64 = 100.0;
const TEXT_MS: f64 = 1000.0;
const CONDITION_SECONDS: f64 = 5.0;
const FIRST_HIT_MS: f64 = 300.0;
const CANCEL_MS: f64 = 100.0;

pub(super) struct PageTiming {
    pub(super) full_page: Option<Duration>,
    pub(super) count: Option<Duration>,
    pub(super) elapsed: Duration,
    pub(super) rows: usize,
    pub(super) total: Option<u64>,
    pub(super) next: Option<GameCursor>,
    pub(super) progress: bool,
}

pub(super) fn run(db: &Path) -> Result<(), String> {
    filter_page::measure(db)?;
    explore::measure(db)?;
    exact::measure(db)?;
    player_text::measure(db)?;
    condition::measure(db)?;
    condition::measure_sorted_date_and_pages(db)?;
    condition::measure_cancel(db)?;
    player_text::measure_text_cancel(db)?;
    let peak_mib = super::peak_rss_kib() as f64 / 1024.0;
    println!("search peak RSS {peak_mib:.1} MiB");
    report_target(
        "search memory < 500 MiB",
        peak_mib < 500.0,
        &format!("{peak_mib:.1} MiB"),
    );
    Ok(())
}

pub(super) fn run_page(request: &FindGamesRequest) -> Result<PageTiming, String> {
    let started = Instant::now();
    let mut page = None;
    let mut count = None;
    let mut rows = 0;
    let mut progress = false;
    let result = DuckDbFinder::new()
        .find_games(FindGamesJob {
            request,
            cancel: &Cancel::new(),
            on_event: &mut |event| match event {
                FindGamesEvent::Hits(hits) => {
                    if !hits.is_empty() {
                        page = Some(started.elapsed());
                    }
                    rows += hits.len();
                }
                FindGamesEvent::Count(_) => count = Some(started.elapsed()),
                FindGamesEvent::Progress(_) => progress = true,
            },
        })
        .map_err(|error| error.to_string())?;
    Ok(PageTiming {
        full_page: page,
        count,
        elapsed: started.elapsed(),
        rows,
        total: result.total,
        next: result.next,
        progress,
    })
}

pub(super) fn page_ms(timing: &PageTiming, label: &str) -> Result<f64, String> {
    timing
        .full_page
        .map(|value| value.as_secs_f64() * 1000.0)
        .ok_or_else(|| format!("{label} emitted no hits"))
}

pub(super) fn capture_condition() -> BoardCondition {
    BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![BoardRule::PieceCaptured(CapturedPiece::Any)],
        }],
    }
}

pub(super) fn condition_request(
    db: &Path,
    order: GameOrder,
    after: Option<GameCursor>,
) -> FindGamesRequest {
    FindGamesRequest {
        database: db.to_path_buf(),
        filter: GameFilter::default(),
        condition: Some(capture_condition()),
        order,
        after,
        limit: 100,
    }
}
