//! Opening another colour as an ordered background request.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use shakmaty::Color;

use super::super::error::PracticeError;
use super::super::open_repertoire::OpenedRepertoire;
use super::super::play_session::SessionOptions;
use super::super::port::PracticeStore;
use super::super::schedule_progress::PracticeTime;
use super::{GameComparison, PracticeFlow, PracticeSaveState, PracticeScreen};
use crate::locate_game::remap_path;

/// A sendable request to open the repertoire for another colour.
pub struct PracticeOpenRequest {
    pub(super) order: u64,
    pub(super) path: PathBuf,
    pub(super) color: Color,
    pub(super) time: PracticeTime,
}

impl PracticeOpenRequest {
    /// The rising open order of this request.
    pub const fn order(&self) -> u64 {
        self.order
    }

    /// The colour this request opens.
    pub const fn color(&self) -> Color {
        self.color
    }

    /// Reads the repertoire and its progress for the requested colour.
    pub fn run(self, store: &dyn PracticeStore) -> PracticeOpenResult {
        let outcome =
            OpenedRepertoire::open(&self.path, self.color, store, self.time).map_err(Arc::new);
        PracticeOpenResult {
            order: self.order,
            color: self.color,
            outcome,
        }
    }
}

/// The result of one background repertoire open, taken in on the UI thread.
pub struct PracticeOpenResult {
    pub(super) order: u64,
    pub(super) color: Color,
    pub(super) outcome: Result<OpenedRepertoire, Arc<PracticeError>>,
}

impl PracticeOpenResult {
    /// The rising open order this result answers.
    pub const fn order(&self) -> u64 {
        self.order
    }

    /// The colour this result tried to open.
    pub const fn color(&self) -> Color {
        self.color
    }
}

/// The name shown for a repertoire file.
pub(in crate::practice_openings) fn repertoire_name(path: &Path) -> String {
    let name = path.file_stem().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

pub(super) struct OpenTarget {
    pub(super) order: u64,
    pub(super) color: Color,
}

pub(super) struct InFlightOpen {
    pub(super) order: u64,
}

impl PracticeFlow {
    /// Takes the next colour open when the old progress is written.
    pub fn take_open_request(&mut self, now: PracticeTime) -> Option<PracticeOpenRequest> {
        if self.open_in_flight.is_some() || self.unsaved || self.in_flight.is_some() {
            return None;
        }
        let target = self.desired_open.as_ref()?;
        let order = target.order;
        let color = target.color;
        self.open_in_flight = Some(InFlightOpen { order });
        Some(PracticeOpenRequest {
            order,
            path: self.opened.path().to_path_buf(),
            color,
            time: now,
        })
    }

    /// Takes in a finished colour open and ignores stale results.
    ///
    /// # Errors
    ///
    /// Returns the load error for the latest request after restoring the
    /// previous colour and screen.
    pub fn take_open_result(
        &mut self,
        result: PracticeOpenResult,
        now: PracticeTime,
    ) -> Result<(), Arc<PracticeError>> {
        let Some(in_flight) = self.open_in_flight.as_ref() else {
            return Ok(());
        };
        if result.order != in_flight.order {
            return Ok(());
        }
        self.open_in_flight = None;
        if !self
            .desired_open
            .as_ref()
            .is_some_and(|desired| desired.order == result.order)
        {
            return Ok(());
        }
        self.desired_open = None;
        let color = result.color;
        match result.outcome {
            Ok(opened) => {
                self.previous_view = None;
                self.apply_opened(opened, color, now);
                Ok(())
            }
            Err(error) => {
                self.open_failed(Arc::clone(&error));
                Err(error)
            }
        }
    }

    /// Reads the file again, because it may have been edited meanwhile.
    ///
    /// Only the overview follows the file; a running session keeps its cards.
    pub fn reload(&mut self) {
        if matches!(self.view.screen, PracticeScreen::Overview) && self.desired_open.is_none() {
            let color = self.opened.repertoire.color();
            self.request_open(color);
        }
    }

    /// Follows a renamed repertoire file or folder.
    pub fn rename_path(&mut self, from: &Path, to: &Path) {
        if let Some(path) = remap_path(self.opened.path(), from, to) {
            self.view.repertoire_name = repertoire_name(&path);
            self.opened.set_path(path);
        }
    }

    /// Gives up a colour open whose background work ended without a result.
    pub fn open_stopped(&mut self) {
        self.open_in_flight = None;
        if self.desired_open.is_some() {
            self.open_failed(Arc::new(PracticeError::Stopped));
        }
    }

    fn request_open(&mut self, color: Color) {
        let order = self.next_open_order;
        self.next_open_order = self.next_open_order.saturating_add(1);
        self.desired_open = Some(OpenTarget { order, color });
    }

    pub(super) fn change_color(&mut self, color: Color) {
        let already_loading = matches!(self.view.screen, PracticeScreen::Loading(_));
        if color == self.opened.repertoire.color() {
            if already_loading {
                self.restore_previous();
            }
            return;
        }
        if let Some(target) = &self.desired_open
            && target.color == color
        {
            return;
        }
        if !already_loading {
            self.previous_view = Some(self.view.clone());
        }
        self.request_open(color);
        self.view.open_error = None;
        self.view.screen = PracticeScreen::Loading(color);
    }

    fn apply_opened(&mut self, opened: OpenedRepertoire, color: Color, now: PracticeTime) {
        let stats = Arc::new(opened.progress.stats(
            &opened.repertoire,
            now,
            SessionOptions::default().daily_new_limit,
        ));
        // A comparison with games holds as long as the moves are the same.
        if !opened.has_same_moves(&self.opened) {
            self.view.gaps = Arc::new(opened.repertoire.coverage());
            self.view.comparison = GameComparison::None;
        }
        self.opened = opened;
        self.session = None;
        self.progress_version = 0;
        self.unsaved = false;
        self.stats_dirty = false;
        self.stats_day = now.day();
        self.in_flight = None;
        // Reading the same progress again no longer reports what was wrong with it.
        if color != self.view.color || self.opened.notice.is_some() {
            self.view.notice.clone_from(&self.opened.notice);
        }
        self.view.color = color;
        self.view.stats = stats;
        self.view.open_error = None;
        self.view.save = PracticeSaveState::Idle;
        self.view.screen = PracticeScreen::Overview;
    }

    fn open_failed(&mut self, error: Arc<PracticeError>) {
        self.restore_previous();
        self.view.open_error = Some(error);
    }

    pub(super) fn cancel_after_save_failure(&mut self) {
        if self.desired_open.is_some() {
            self.restore_previous();
        }
    }

    fn restore_previous(&mut self) {
        let save = self.view.save.clone();
        let (gaps, comparison) = (Arc::clone(&self.view.gaps), self.view.comparison.clone());
        self.desired_open = None;
        self.open_in_flight = None;
        let mut previous = self
            .previous_view
            .take()
            .unwrap_or_else(|| self.view.clone());
        previous.save = save;
        previous.gaps = gaps;
        previous.comparison = comparison;
        self.view = previous;
    }
}
