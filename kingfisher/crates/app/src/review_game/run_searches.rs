//! One engine session that searches the missing positions from the end back.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::run_engine::{
    BestMove, EngineBinary, EngineError, EngineLauncher, EngineSession, LineSink, MultiPv,
    OptionValue, SearchEnd, SearchLimit, SearchLine, SearchRequest,
};
use crate::run_jobs::{Cancel, Reporter};

use super::build_report::needs_searchmoves;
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

/// Everything one review job needs to search its missing positions.
pub(super) struct ReviewJob {
    pub(super) launcher: Arc<dyn EngineLauncher>,
    pub(super) binary: EngineBinary,
    pub(super) options: Vec<OptionValue>,
    pub(super) limit: SearchLimit,
    pub(super) data: MainlineData,
    pub(super) targets: Vec<usize>,
    pub(super) analyses: BTreeMap<usize, PositionEvaluation>,
}

enum SessionOutcome {
    Done,
    Cancelled,
    Failed(ReviewFailure),
}

/// Runs one engine session over the missing positions, last move first.
pub(super) async fn run_review_job(
    job: ReviewJob,
    cancel: Cancel,
    reporter: Reporter<ReviewEvent>,
) {
    if job.targets.is_empty() {
        reporter.report(ReviewEvent::Finished);
        return;
    }
    match run_session(job, &cancel, &reporter).await {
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
    job: ReviewJob,
    cancel: &Cancel,
    reporter: &Reporter<ReviewEvent>,
) -> SessionOutcome {
    let session = match launch(job.launcher, job.binary, cancel).await {
        Launch::Ready(session) => session,
        Launch::Cancelled => return SessionOutcome::Cancelled,
        Launch::Failed(error) => return SessionOutcome::Failed(ReviewFailure::Engine(error)),
    };
    let mut session = session;
    let options = force_two_lines(job.options);
    if let Some(outcome) = configure(&mut session, &options, cancel).await {
        close_session(session).await;
        return outcome;
    }
    let run = SearchRun {
        session: &mut session,
        limit: job.limit,
        data: &job.data,
        targets: job.targets,
        analyses: job.analyses,
        cancel,
        reporter,
    };
    let outcome = run.run().await;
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

struct SearchRun<'a> {
    session: &'a mut Box<dyn EngineSession>,
    limit: SearchLimit,
    data: &'a MainlineData,
    targets: Vec<usize>,
    analyses: BTreeMap<usize, PositionEvaluation>,
    cancel: &'a Cancel,
    reporter: &'a Reporter<ReviewEvent>,
}

impl SearchRun<'_> {
    async fn run(mut self) -> SessionOutcome {
        let multipv = two_lines();
        let targets = std::mem::take(&mut self.targets);
        for index in targets.into_iter().rev() {
            match self.evaluate_position(index, multipv).await {
                Ok(SearchStep::Continue) => {}
                Ok(SearchStep::Cancelled) => return SessionOutcome::Cancelled,
                Err(failure) => return SessionOutcome::Failed(failure),
            }
        }
        SessionOutcome::Done
    }

    async fn evaluate_position(
        &mut self,
        index: usize,
        multipv: MultiPv,
    ) -> Result<SearchStep, ReviewFailure> {
        let Some((mut evaluation, _)) = self.search_at(index, Vec::new(), multipv).await? else {
            return Ok(SearchStep::Cancelled);
        };
        self.analyses.insert(index, evaluation.clone());
        if let Some(played) = needs_searchmoves(self.data, &self.analyses, index) {
            let Some((restricted, best_move)) =
                self.search_at(index, vec![played], multipv).await?
            else {
                return Ok(SearchStep::Cancelled);
            };
            if best_move == BestMove::Move(played)
                && let Some(line) = restricted.line_for_move(played).cloned()
            {
                evaluation = evaluation.with_restricted(line);
                self.analyses.insert(index, evaluation.clone());
            }
        }
        self.reporter
            .report(ReviewEvent::Evaluated { index, evaluation });
        Ok(SearchStep::Continue)
    }

    async fn search_at(
        &mut self,
        index: usize,
        searchmoves: Vec<shakmaty::Move>,
        multipv: MultiPv,
    ) -> Result<Option<(PositionEvaluation, BestMove)>, ReviewFailure> {
        let mut request = self
            .data
            .search_request(index, self.limit, multipv)
            .ok_or(ReviewFailure::InvalidEvaluation)?;
        request.searchmoves = searchmoves;
        let position = self
            .data
            .positions
            .get(index)
            .ok_or(ReviewFailure::InvalidEvaluation)?;
        match search_one(self.session, request, self.cancel).await {
            SearchResult::Cancelled => Ok(None),
            SearchResult::Failed(failure) => Err(failure),
            SearchResult::Completed { lines, end } => {
                let evaluation = build_evaluation(position, &lines, &end.best_move)?;
                Ok(Some((evaluation, end.best_move)))
            }
        }
    }
}

enum SearchStep {
    Continue,
    Cancelled,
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
        Err(error) => SearchResult::Failed(ReviewFailure::Engine(error)),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Closes a session within a bounded time.
pub(super) async fn close_session(session: Box<dyn EngineSession>) {
    drop(tokio::time::timeout(CLOSE_TIMEOUT, session.close()).await);
}

/// The number of principal variations a review requests.
pub(super) fn two_lines() -> MultiPv {
    MultiPv::new(2).unwrap_or_default()
}
