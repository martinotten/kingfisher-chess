//! One practice tab: choosing a repertoire, opening it and practising it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use shakmaty::Color;

use super::error::PracticeError;
use super::open_repertoire::OpenedRepertoire;
use super::port::PracticeStore;
use super::practice_flow::PracticeFlow;
use super::practice_flow::open_progress::repertoire_name;
use super::remember_repertoires::PracticeSettings;
use super::schedule_progress::PracticeTime;

#[cfg(test)]
mod tests;

/// How long a correct answer stays visible before the next card follows.
pub const AUTO_NEXT_DELAY: Duration = Duration::from_millis(900);

/// A sendable request to open a chosen repertoire.
pub struct RepertoireRequest {
    order: u64,
    path: PathBuf,
    color: Option<Color>,
    time: PracticeTime,
}

impl RepertoireRequest {
    /// Reads the repertoire and its progress on a background thread.
    pub fn run(self, store: &dyn PracticeStore) -> RepertoireResult {
        let outcome =
            OpenedRepertoire::open(&self.path, self.color, store, self.time).map_err(Arc::new);
        RepertoireResult {
            order: self.order,
            outcome,
        }
    }
}

/// The answer to one [`RepertoireRequest`].
pub struct RepertoireResult {
    order: u64,
    outcome: Result<OpenedRepertoire, Arc<PracticeError>>,
}

struct Opening {
    order: u64,
    path: PathBuf,
}

/// State of one practice tab. Without an open repertoire it offers a choice.
#[derive(Default)]
pub struct PracticeTab {
    flow: Option<PracticeFlow>,
    opening: Option<Opening>,
    last_order: u64,
    error: Option<Arc<PracticeError>>,
    next_at: Option<Duration>,
}

impl PracticeTab {
    /// Creates a tab that asks for a repertoire.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks for the repertoire at `path`; the side trained last is used again.
    pub fn open(
        &mut self,
        path: PathBuf,
        settings: &PracticeSettings,
        time: PracticeTime,
    ) -> RepertoireRequest {
        self.last_order = self.last_order.saturating_add(1);
        self.error = None;
        self.opening = Some(Opening {
            order: self.last_order,
            path: path.clone(),
        });
        RepertoireRequest {
            order: self.last_order,
            color: settings.color_of(&path),
            path,
            time,
        }
    }

    /// Takes in an opened repertoire and remembers it. Answers to an older
    /// request are ignored.
    pub fn take_opened(
        &mut self,
        result: RepertoireResult,
        settings: &mut PracticeSettings,
        time: PracticeTime,
    ) {
        let expected = self.opening.as_ref().map(|opening| opening.order);
        if expected != Some(result.order) {
            return;
        }
        self.opening = None;
        match result.outcome {
            Ok(opened) => {
                settings.remember(opened.path(), opened.repertoire.color());
                let name = repertoire_name(opened.path());
                let mut flow = PracticeFlow::new(opened, name, time);
                flow.restore_options(settings.mode, settings.auto_next);
                self.flow = Some(flow);
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Gives up opening after its background work ended without a result.
    pub fn opening_stopped(&mut self) {
        if self.opening.take().is_some() {
            self.error = Some(Arc::new(PracticeError::Stopped));
        }
    }

    /// Goes back to the choice of a repertoire, unless answers are unsaved.
    pub fn choose_another(&mut self) {
        if self.flow.as_ref().is_some_and(PracticeFlow::has_unsaved) {
            return;
        }
        self.flow = None;
        self.next_at = None;
    }

    /// The practice of the open repertoire.
    pub const fn flow(&self) -> Option<&PracticeFlow> {
        self.flow.as_ref()
    }

    /// The practice of the open repertoire, to act on it.
    pub const fn flow_mut(&mut self) -> Option<&mut PracticeFlow> {
        self.flow.as_mut()
    }

    /// The file being opened.
    pub fn opening(&self) -> Option<&Path> {
        self.opening.as_ref().map(|opening| opening.path.as_path())
    }

    /// Why the chosen repertoire could not be opened.
    pub const fn error(&self) -> Option<&Arc<PracticeError>> {
        self.error.as_ref()
    }

    /// Whether this tab shows or opens the repertoire at `path`.
    pub fn uses_file(&self, path: &Path) -> bool {
        self.opening() == Some(path) || self.flow().is_some_and(|flow| flow.path() == path)
    }

    /// Starts or stops the wait before the next card, seen from `clock`.
    ///
    /// A card must not pass behind another tab, so nothing waits unless `visible`.
    pub fn plan_next(&mut self, clock: Duration, visible: bool) {
        let waits = visible && self.flow().is_some_and(PracticeFlow::goes_on_alone);
        if !waits {
            self.next_at = None;
        } else if self.next_at.is_none() {
            self.next_at = Some(clock.saturating_add(AUTO_NEXT_DELAY));
        }
    }

    /// When the next card follows by itself.
    pub const fn next_at(&self) -> Option<Duration> {
        self.next_at
    }

    /// When the tab changes by itself: the next card follows or one becomes due.
    pub fn next_change(&self, clock: Duration, time: PracticeTime) -> Option<Duration> {
        let due = self.flow().and_then(|flow| flow.next_due_in(time));
        let due = due.map(|wait| clock.saturating_add(wait));
        self.next_at.into_iter().chain(due).min()
    }

    /// Whether the next card is due at `clock`; it is announced once.
    pub fn take_next(&mut self, clock: Duration) -> bool {
        let due = self.next_at.is_some_and(|at| at <= clock);
        if due {
            self.next_at = None;
        }
        due
    }
}
