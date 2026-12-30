//! One engine session that searches the missing positions from the end back.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::run_engine::{
    EngineBinary, EngineError, EngineLauncher, EngineSession, LineSink, MultiPv, OptionValue,
    SearchEnd, SearchLimit, SearchLine, SearchRequest,
};
use crate::run_jobs::{Cancel, Reporter};

use super::error::ReviewFailure;
use super::read_engine_lines::{PositionEvaluation, build_evaluation};
use super::read_mainline::MainlineData;

/// How long closing an engine session may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Internal events of one review run.
pub(super) enum ReviewEvent {
    Evaluated {
        index: usize,
        evaluation: PositionEvaluation,
    },
    Finished,
    Failed(ReviewFailure),
}

enum SessionOutcome {
    Done,
    Cancelled,
    Failed(ReviewFailure),
}

/// Runs one engine session over the missing positions, last move first.
pub(super) async fn run_review_job(
    launcher: Arc<dyn EngineLauncher>,
    binary: EngineBinary,
    options: Vec<OptionValue>,
    limit: SearchLimit,
    data: MainlineData,
    targets: Vec<usize>,
    cancel: Cancel,
    reporter: Reporter<ReviewEvent>,
) {
    if targets.is_empty() {
        reporter.report(ReviewEvent::Finished);
        return;
    }
    let options = force_two_lines(options);
    match run_session(
        launcher, binary, options, limit, &data, targets, &cancel, &reporter,
    )
    .await
    {
        SessionOutcome::Done => reporter.report(ReviewEvent::Finished),
        SessionOutcome::Failed(failure) => reporter.report(ReviewEvent::Failed(failure)),
        SessionOutcome::Cancelled => {}
    }
}

/// Ensures the search asks for the played and the best line.
fn force_two_lines(mut options: Vec<OptionValue>) -> Vec<OptionValue> {
    options.retain(|option| !option.name().eq_ignore_ascii_case("MultiPV"));
    options.push(OptionValue::Spin {
        name: "MultiPV".to_owned(),
        value: 2,
    });
    options
}

async fn run_session(
    launcher: Arc<dyn EngineLauncher>,
    binary: EngineBinary,
    options: Vec<OptionValue>,
    limit: SearchLimit,
    data: &MainlineData,
    targets: Vec<usize>,
    cancel: &Cancel,
    reporter: &Reporter<ReviewEvent>,
) -> SessionOutcome {
    let session = match launch(launcher, binary, cancel).await {
        Launch::Ready(session) => session,
        Launch::Cancelled => return SessionOutcome::Cancelled,
        Launch::Failed(error) => return SessionOutcome::Failed(ReviewFailure::Engine(error)),
    };
    let mut session = session;
    if let Some(outcome) = configure(&mut session, &options, cancel).await {
        close_session(session).await;
        return outcome;
    }
    let outcome = search_all(&mut session, limit, data, targets, cancel, reporter).await;
    close_session(session).await;
    outcome
}

enum Launch {
    Ready(Box<dyn EngineSession>),
    Cancelled,
    Failed(EngineError),
}

async fn launch(
    launcher: Arc<dyn EngineLauncher>,
    binary: EngineBinary,
    cancel: &Cancel,
) -> Launch {
    let future = launcher.launch(binary, cancel.clone());
    tokio::pin!(future);
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Launch::Cancelled,
        result = &mut future => result,
    };
    if cancel.is_cancelled() {
        if let Ok(session) = result {
            close_session(session).await;
        }
        return Launch::Cancelled;
    }
    match result {
        Ok(session) => Launch::Ready(session),
        Err(error) => Launch::Failed(error),
    }
}

async fn configure(
    session: &mut Box<dyn EngineSession>,
    options: &[OptionValue],
    cancel: &Cancel,
) -> Option<SessionOutcome> {
    let future = session.configure(options);
    tokio::pin!(future);
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        result = &mut future => Some(result),
    };
    match result {
        None => Some(SessionOutcome::Cancelled),
        Some(Ok(())) => None,
        Some(Err(error)) => Some(SessionOutcome::Failed(ReviewFailure::Engine(error))),
    }
}

async fn search_all(
    session: &mut Box<dyn EngineSession>,
    limit: SearchLimit,
    data: &MainlineData,
    targets: Vec<usize>,
    cancel: &Cancel,
    reporter: &Reporter<ReviewEvent>,
) -> SessionOutcome {
    let multipv = two_lines();
    for index in targets.into_iter().rev() {
        if cancel.is_cancelled() {
            return SessionOutcome::Cancelled;
        }
        let Some(request) = data.search_request(index, limit, multipv) else {
            return SessionOutcome::Failed(ReviewFailure::InvalidEvaluation);
        };
        let Some(position) = data.positions.get(index) else {
            return SessionOutcome::Failed(ReviewFailure::InvalidEvaluation);
        };
        let result = search_one(session, request, cancel).await;
        let evaluation = match result {
            SearchResult::Cancelled => return SessionOutcome::Cancelled,
            SearchResult::Failed(failure) => return SessionOutcome::Failed(failure),
            SearchResult::Completed { lines, end } => {
                match build_evaluation(position, &lines, &end.best_move) {
                    Ok(evaluation) => evaluation,
                    Err(failure) => return SessionOutcome::Failed(failure),
                }
            }
        };
        reporter.report(ReviewEvent::Evaluated { index, evaluation });
    }
    SessionOutcome::Done
}

enum SearchResult {
    Completed {
        lines: BTreeMap<u16, SearchLine>,
        end: SearchEnd,
    },
    Cancelled,
    Failed(ReviewFailure),
}

async fn search_one(
    session: &mut Box<dyn EngineSession>,
    request: SearchRequest,
    cancel: &Cancel,
) -> SearchResult {
    let collected = Arc::new(Mutex::new(BTreeMap::new()));
    let sink = {
        let collected = Arc::clone(&collected);
        LineSink::new(move |line| {
            lock(&collected).insert(line.multipv.get(), line);
        })
    };
    let future = session.search(request, cancel.clone(), sink);
    tokio::pin!(future);
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => return SearchResult::Cancelled,
        result = &mut future => result,
    };
    match result {
        Ok(end) => {
            let lines = lock(&collected).clone();
            SearchResult::Completed { lines, end }
        }
        Err(EngineError::Cancelled) if cancel.is_cancelled() => SearchResult::Cancelled,
        Err(error) => SearchResult::Failed(ReviewFailure::Engine(error)),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Closes a session within a bounded time.
pub(super) async fn close_session(session: Box<dyn EngineSession>) {
    drop(tokio::time::timeout(CLOSE_TIMEOUT, session.close()).await);
}

/// The number of principal variations a review requests.
pub(super) fn two_lines() -> MultiPv {
    MultiPv::new(2).unwrap_or_default()
}
