//! Shared state and snapshots of one running game review.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use tokio::sync::watch;

use crate::run_jobs::JobEnd;
use kingfisher_domain::edit_tree::{Applied, Revision};

use super::build_report::{GameReport, PartialReview, PartialTracker, build_report};
use super::describe_review::ReviewRequest;
use super::error::{ReviewError, ReviewFailure};
use super::read_engine_lines::PositionEvaluation;
use super::read_mainline::MainlineData;
use super::run_searches::ReviewEvent;
use crate::edit_game::EditedGame;

/// Lifecycle state of a game review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewStatus {
    /// No review has been started.
    Idle,
    /// The engine is working on the missing positions.
    Running,
    /// The review was stopped by the user; partial results remain.
    Cancelled,
    /// The engine or its output failed; partial results remain.
    Failed(ReviewFailure),
    /// The complete report is ready.
    Finished,
}

/// How many positions were evaluated out of how many need an engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReviewProgress {
    /// Positions that have an engine evaluation.
    pub completed: usize,
    /// Positions that need an engine evaluation in total.
    pub total: usize,
}

impl ReviewProgress {
    /// Whether all positions have an evaluation.
    pub fn is_complete(self) -> bool {
        self.completed >= self.total
    }
}

/// A view of the review at one moment.
#[derive(Clone, Debug)]
pub struct ReviewSnapshot {
    /// Current lifecycle state.
    pub status: ReviewStatus,
    /// Position-based engine progress.
    pub progress: ReviewProgress,
    /// Partial rating and move reports from analysed positions.
    pub partial: PartialReview,
    /// Complete report, present only when the status is [`ReviewStatus::Finished`].
    pub report: Option<GameReport>,
    /// Revision of the game right after the report was applied to it.
    pub applied: Option<Revision>,
}

/// Whether a report still belongs to the game as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportFit {
    /// The game is the one that was reviewed.
    Current,
    /// The report has been written into the game.
    Applied,
    /// The game was changed in another way since the review.
    Outdated,
}

impl ReviewSnapshot {
    /// What is shown before the first review.
    pub fn idle() -> Self {
        Self {
            status: ReviewStatus::Idle,
            progress: ReviewProgress::default(),
            partial: PartialReview::default(),
            report: None,
            applied: None,
        }
    }

    /// How the report relates to a game with `revision`, or `None` without a report.
    pub fn report_fit(&self, revision: Revision) -> Option<ReportFit> {
        let report = self.report.as_ref()?;
        Some(if self.applied == Some(revision) {
            ReportFit::Applied
        } else if report.revision == revision {
            ReportFit::Current
        } else {
            ReportFit::Outdated
        })
    }

    /// The failure that stopped the review, if it failed.
    pub fn failure(&self) -> Option<&ReviewFailure> {
        match &self.status {
            ReviewStatus::Failed(failure) => Some(failure),
            _ => None,
        }
    }

    /// Whether the review is still running.
    pub fn is_running(&self) -> bool {
        self.status == ReviewStatus::Running
    }

    /// Whether the complete report is ready.
    pub fn is_finished(&self) -> bool {
        self.status == ReviewStatus::Finished
    }

    /// Whether the partial result can be continued after a stop or failure.
    pub fn can_continue(&self) -> bool {
        matches!(
            self.status,
            ReviewStatus::Cancelled | ReviewStatus::Failed(_)
        ) && !self.progress.is_complete()
    }
}

struct State {
    generation: u64,
    version: u64,
    request: Option<ReviewRequest>,
    data: Option<MainlineData>,
    analyses: BTreeMap<usize, PositionEvaluation>,
    status: ReviewStatus,
    partial: PartialReview,
    tracker: Option<PartialTracker>,
    report: Option<GameReport>,
    applied: Option<Revision>,
}

impl State {
    fn new() -> Self {
        Self {
            generation: 0,
            version: 0,
            request: None,
            data: None,
            analyses: BTreeMap::new(),
            status: ReviewStatus::Idle,
            partial: PartialReview::default(),
            tracker: None,
            report: None,
            applied: None,
        }
    }
}

/// Everything needed to continue a stopped review.
pub(super) struct ResumePlan {
    pub(super) generation: u64,
    pub(super) request: ReviewRequest,
    pub(super) data: MainlineData,
    pub(super) missing: Vec<usize>,
    pub(super) analyses: BTreeMap<usize, PositionEvaluation>,
}

pub(super) struct SharedState {
    state: Mutex<State>,
    changed: watch::Sender<u64>,
    last_read: AtomicU64,
}

impl SharedState {
    pub(super) fn new() -> Self {
        let (changed, _) = watch::channel(0);
        Self {
            state: Mutex::new(State::new()),
            changed,
            last_read: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn touch(&self, state: &mut State) {
        state.version = state.version.wrapping_add(1);
        self.changed.send_replace(state.version);
    }

    /// Begins a fresh review and returns its generation and search targets.
    pub(super) fn begin(&self, request: ReviewRequest, data: MainlineData) -> (u64, Vec<usize>) {
        let targets = data.targets.clone();
        let tracker = PartialTracker::new(&data, &BTreeMap::new());
        let mut state = self.lock();
        state.generation = state.generation.wrapping_add(1);
        state.request = Some(request);
        state.data = Some(data);
        state.analyses.clear();
        state.status = ReviewStatus::Running;
        state.partial = tracker.snapshot();
        state.tracker = Some(tracker);
        state.report = None;
        state.applied = None;
        self.touch(&mut state);
        (state.generation, targets)
    }

    /// Marks the current review cancelled without discarding its analyses.
    pub(super) fn cancel(&self) {
        let mut state = self.lock();
        if state.status == ReviewStatus::Running {
            state.status = ReviewStatus::Cancelled;
            self.touch(&mut state);
        }
    }

    /// Builds the plan to continue a stopped review, if any.
    pub(super) fn prepare_resume(&self) -> Option<ResumePlan> {
        let mut state = self.lock();
        if !matches!(
            state.status,
            ReviewStatus::Cancelled | ReviewStatus::Failed(_)
        ) {
            return None;
        }
        let request = state.request.clone()?;
        let data = state.data.clone()?;
        let missing: Vec<usize> = data
            .targets
            .iter()
            .copied()
            .filter(|index| !state.analyses.contains_key(index))
            .collect();
        let analyses = state.analyses.clone();
        state.generation = state.generation.wrapping_add(1);
        state.status = ReviewStatus::Running;
        state.report = None;
        self.touch(&mut state);
        Some(ResumePlan {
            generation: state.generation,
            request,
            data,
            missing,
            analyses,
        })
    }

    /// Applies one worker event when it belongs to the current generation.
    pub(super) fn apply_event(&self, generation: u64, event: ReviewEvent) {
        let mut state = self.lock();
        if state.generation != generation || state.status != ReviewStatus::Running {
            return;
        }
        match event {
            ReviewEvent::Evaluated { index, evaluation } => {
                record_evaluation(&mut state, index, evaluation);
                self.touch(&mut state);
            }
            ReviewEvent::Finished => {
                if let (Some(request), Some(data)) = (state.request.as_ref(), state.data.as_ref()) {
                    let report = build_report(request, data, &state.analyses);
                    state.partial = PartialReview {
                        rating: report.rating.clone(),
                        moves: report.moves.clone(),
                    };
                    state.report = Some(report);
                    state.status = ReviewStatus::Finished;
                    state.tracker = None;
                    self.touch(&mut state);
                }
            }
            ReviewEvent::Failed(failure) => {
                state.status = ReviewStatus::Failed(failure);
                self.touch(&mut state);
            }
        }
    }

    /// Handles the end of the job when no explicit end event arrived.
    pub(super) fn end_job(&self, generation: u64, end: Option<JobEnd>) {
        let mut state = self.lock();
        if state.generation != generation || state.status != ReviewStatus::Running {
            return;
        }
        state.status = if end == Some(JobEnd::Failed) {
            ReviewStatus::Failed(ReviewFailure::JobFailed)
        } else {
            ReviewStatus::Cancelled
        };
        self.touch(&mut state);
    }

    /// Takes a consistent snapshot and marks it as read for `changed`.
    pub(super) fn snapshot(&self) -> ReviewSnapshot {
        let state = self.lock();
        self.last_read.store(state.version, Ordering::SeqCst);
        ReviewSnapshot {
            status: state.status.clone(),
            progress: ReviewProgress {
                completed: state.analyses.len(),
                total: state.data.as_ref().map_or(0, |data| data.total),
            },
            partial: state.partial.clone(),
            report: state.report.clone(),
            applied: state.applied,
        }
    }

    /// Writes the report into `game` and remembers the revision this made.
    pub(super) fn apply_report(&self, game: &mut EditedGame) -> Result<Applied, ReviewError> {
        let mut state = self.lock();
        let applied = state
            .report
            .as_ref()
            .ok_or(ReviewError::NoReport)?
            .apply(game)?;
        state.applied = Some(game.revision());
        self.touch(&mut state);
        Ok(applied)
    }

    /// Waits until the state changed since the last snapshot or call.
    pub(super) async fn changed(&self) {
        let mut receiver = self.changed.subscribe();
        let last = self.last_read.load(Ordering::SeqCst);
        loop {
            if *receiver.borrow_and_update() != last {
                return;
            }
            if receiver.changed().await.is_err() {
                return;
            }
        }
    }
}

fn record_evaluation(state: &mut State, index: usize, evaluation: PositionEvaluation) {
    state.analyses.insert(index, evaluation);
    let State {
        tracker,
        data,
        analyses,
        partial,
        ..
    } = state;
    if let (Some(tracker), Some(data)) = (tracker.as_mut(), data.as_ref()) {
        tracker.update(index, data, analyses);
        *partial = tracker.snapshot();
    }
}
