//! Whole-game review: engine analysis of a game snapshot, typed report and edits.

mod build_edits;
mod build_report;
mod describe_review;
mod error;
mod read_engine_lines;
mod read_mainline;
mod remember_settings;
mod run_searches;
mod store_state;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;

use tokio::runtime::Handle;

use crate::run_engine::EngineLauncher;
use crate::run_jobs::JobSlot;

use self::read_mainline::MainlineData;
use self::run_searches::{ReviewJob, run_review_job};
use self::store_state::SharedState;

pub use self::build_report::{GameReport, MoveReport, OpeningExit, PartialReview, PhaseReport};
/// Runtime builder for running review jobs in tests.
#[doc(hidden)]
#[allow(
    clippy::disallowed_types,
    reason = "UI tests run the real review flow on a scripted engine runtime"
)]
pub use tokio::runtime::Builder as ReviewRuntimeBuilder;

pub use self::describe_review::{
    ReviewEngine, ReviewLimit, ReviewOptions, ReviewRequest, ReviewSettingName, ReviewSettings,
    ReviewSettingsLoad,
};
pub use self::error::{ReviewError, ReviewFailure};
pub use self::remember_settings::{
    ADD_EVALUATIONS_KEY, ADD_VARIATION_KEY, COMPARE_WITH_BOOK_KEY, ENGINE_KEY, LIMIT_KEY,
    ONLY_MISTAKES_KEY, OVERWRITE_MARKS_KEY,
};
pub use self::store_state::{ReviewProgress, ReviewSnapshot, ReviewStatus};

/// State and background job of one whole-game review.
pub struct GameReview {
    shared: Arc<SharedState>,
    slot: JobSlot<run_searches::ReviewEvent>,
    runtime: Handle,
    launcher: Arc<dyn EngineLauncher>,
    generation: u64,
}

impl GameReview {
    /// Creates an idle review backed by `launcher` and `runtime`.
    pub fn new(launcher: Arc<dyn EngineLauncher>, runtime: &Handle) -> Self {
        Self {
            shared: Arc::new(SharedState::new()),
            slot: JobSlot::new(),
            runtime: runtime.clone(),
            launcher,
            generation: 0,
        }
    }

    /// Starts a fresh review, cancelling any earlier run.
    ///
    /// # Errors
    ///
    /// Returns [`ReviewError::EmptyEngine`], [`ReviewError::InvalidOption`],
    /// [`ReviewError::InvalidLimit`] or [`ReviewError::InvalidTree`] when the
    /// request cannot be run.
    pub fn start(&mut self, request: ReviewRequest) -> Result<(), ReviewError> {
        validate_request(&request)?;
        let data = MainlineData::read(&request.tree).ok_or(ReviewError::InvalidTree)?;
        let limit = request
            .limit
            .to_search_limit()
            .ok_or(ReviewError::InvalidLimit)?;
        let job = ReviewJob {
            launcher: Arc::clone(&self.launcher),
            binary: request.engine.binary.clone(),
            options: request.engine.options.clone(),
            limit,
            data: data.clone(),
            targets: Vec::new(),
            analyses: BTreeMap::new(),
        };
        let (generation, targets) = self.shared.begin(request, data);
        self.generation = generation;
        self.spawn(generation, ReviewJob { targets, ..job });
        Ok(())
    }

    /// Continues a failed or cancelled review with the positions already done.
    ///
    /// # Errors
    ///
    /// Returns [`ReviewError::NothingToContinue`] when no stopped review has
    /// missing positions, or [`ReviewError::InvalidLimit`] for a broken limit.
    pub fn resume(&mut self) -> Result<(), ReviewError> {
        let Some(plan) = self.shared.prepare_resume() else {
            return Err(ReviewError::NothingToContinue);
        };
        let limit = plan
            .request
            .limit
            .to_search_limit()
            .ok_or(ReviewError::InvalidLimit)?;
        let job = ReviewJob {
            launcher: Arc::clone(&self.launcher),
            binary: plan.request.engine.binary,
            options: plan.request.engine.options,
            limit,
            data: plan.data,
            targets: plan.missing,
            analyses: plan.analyses,
        };
        self.generation = plan.generation;
        self.spawn(plan.generation, job);
        Ok(())
    }

    /// Cancels the running review at once; computed positions stay available.
    pub fn cancel(&mut self) {
        self.shared.cancel();
        self.slot.cancel();
    }

    /// Whether a review job is currently running.
    pub fn is_running(&self) -> bool {
        self.slot.is_running()
    }

    /// The current status, progress and partial or final result.
    pub fn snapshot(&self) -> ReviewSnapshot {
        self.shared.snapshot()
    }

    /// Waits until the state changes since the last snapshot or call.
    pub async fn changed(&self) {
        self.shared.changed().await;
    }

    fn spawn(&mut self, generation: u64, job: ReviewJob) {
        let mut updates = self.slot.start(&self.runtime, move |cancel, reporter| {
            run_review_job(job, cancel, reporter)
        });
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            while let Some(event) = updates.next().await {
                shared.apply_event(generation, event);
            }
            shared.end_job(generation, updates.end());
        });
    }
}

fn validate_request(request: &ReviewRequest) -> Result<(), ReviewError> {
    if request.engine.binary.path.as_os_str().is_empty() {
        return Err(ReviewError::EmptyEngine);
    }
    if let Some(option) = request
        .engine
        .options
        .iter()
        .find(|option| !describe_review::option_is_valid(option))
    {
        return Err(ReviewError::InvalidOption {
            name: option.name().to_owned(),
        });
    }
    if request
        .engine
        .binary
        .arguments
        .iter()
        .any(|argument| argument.contains(['\n', '\r']))
    {
        return Err(ReviewError::InvalidOption {
            name: String::new(),
        });
    }
    if !request.limit.is_valid() {
        return Err(ReviewError::InvalidLimit);
    }
    Ok(())
}
