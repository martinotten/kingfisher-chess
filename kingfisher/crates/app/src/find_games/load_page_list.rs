//! Shared paging state for the game, player and tournament lists.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use super::describe_game::{FindGamesProgress, FindGamesRequest, FindGamesResult, GameRow};
use super::error::FindGamesError;
use super::find_state::FILTER_DELAY;

mod describe_page;

use self::describe_page::{PagedRequest, RowKey};

/// Result of one list page request.
type PageResult<R, C> = Result<(Vec<R>, u64, Option<C>), FindGamesError>;

/// One paged list with loading, error, debounce and selection state.
#[derive(Clone, Debug)]
pub(super) struct PageList<Q: PagedRequest, R: RowKey> {
    request: Q,
    has_request: bool,
    rows: Arc<Vec<R>>,
    total: Option<u64>,
    next: Option<Q::Cursor>,
    loading: bool,
    error: Option<FindGamesError>,
    generation: u64,
    selected: Option<R::Key>,
    awaiting_replacement: bool,
    stale: bool,
    pending_due: Option<Instant>,
    progress: Option<FindGamesProgress>,
    limit_reached: bool,
    row_limit: usize,
}

impl<Q: PagedRequest, R: RowKey> Default for PageList<Q, R> {
    fn default() -> Self {
        Self {
            request: Q::default(),
            has_request: false,
            rows: Arc::new(Vec::new()),
            total: None,
            next: None,
            loading: false,
            error: None,
            generation: 0,
            selected: None,
            awaiting_replacement: false,
            stale: false,
            pending_due: None,
            progress: None,
            limit_reached: false,
            row_limit: usize::MAX,
        }
    }
}

impl<Q: PagedRequest, R: RowKey> PageList<Q, R> {
    /// Creates a list with an initial request and a maximum row count.
    pub(super) fn with_request(request: Q, row_limit: usize) -> Self {
        Self {
            request,
            row_limit,
            ..Self::default()
        }
    }

    /// Current request.
    pub(super) fn request(&self) -> &Q {
        &self.request
    }

    /// Mutable access to the pending request.
    pub(super) fn request_mut(&mut self) -> &mut Q {
        &mut self.request
    }

    /// Whether a request was set after the list was created.
    pub(super) fn has_request(&self) -> bool {
        self.has_request
    }

    /// Loaded rows.
    pub(super) fn rows(&self) -> &[R] {
        self.rows.as_slice()
    }

    /// Total rows once the first page arrived.
    pub(super) fn total(&self) -> Option<u64> {
        self.total
    }

    /// Whether a page job is running.
    pub(super) fn loading(&self) -> bool {
        self.loading
    }

    /// Last error.
    pub(super) fn error(&self) -> Option<&FindGamesError> {
        self.error.as_ref()
    }

    /// Current condition scan progress.
    pub(super) fn progress(&self) -> Option<FindGamesProgress> {
        self.progress
    }

    /// Current generation.
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether the visible rows belong to an older request.
    pub(super) fn is_stale(&self) -> bool {
        self.stale
    }

    /// Whether loading stopped at the row limit.
    pub(super) fn is_limited(&self) -> bool {
        self.limit_reached
    }

    /// Whether another page may be requested now.
    pub(super) fn has_more(&self) -> bool {
        if self.loading
            || self.error.is_some()
            || self.next.is_none()
            || self.rows.len() >= self.row_limit
        {
            return false;
        }
        self.total
            .is_none_or(|total| total > self.rows.len() as u64)
    }

    /// Selected row index, derived from the selected key.
    pub(super) fn selected(&self) -> Option<usize> {
        let key = self.selected.as_ref()?;
        self.rows.iter().position(|row| &row.key() == key)
    }

    /// Selected row.
    pub(super) fn selected_row(&self) -> Option<&R> {
        self.selected().and_then(|index| self.rows.get(index))
    }

    /// Selects a row by key and reports whether it is present.
    pub(super) fn select_key(&mut self, key: &R::Key) -> bool {
        if self.rows.iter().any(|row| &row.key() == key) {
            self.selected = Some(key.clone());
            true
        } else {
            false
        }
    }

    /// Drops one row that no longer exists. Its neighbour takes over the selection.
    pub(super) fn remove_key(&mut self, key: &R::Key) -> bool {
        let Some(index) = self.rows.iter().position(|row| &row.key() == key) else {
            return false;
        };
        Arc::make_mut(&mut self.rows).remove(index);
        self.total = self.total.map(|total| total.saturating_sub(1));
        if self.selected.as_ref() == Some(key) {
            let neighbour = self.rows.get(index).or_else(|| self.rows.last());
            self.selected = neighbour.map(RowKey::key);
        }
        true
    }

    /// Clears the last error.
    pub(super) fn dismiss_error(&mut self) {
        self.error = None;
    }

    /// Marks the current rows as belonging to an older request.
    pub(super) fn mark_stale(&mut self) {
        self.stale = true;
    }

    /// Records a typed request and schedules it for the debounce delay.
    pub(super) fn schedule(&mut self, mut request: Q, database: &Path, now: Instant) -> Q {
        request.set_database(database);
        request.set_after(None);
        self.request = request.clone();
        self.has_request = true;
        self.pending_due = Some(now + FILTER_DELAY);
        request
    }

    /// Applies a request immediately, for Enter and discrete choices.
    pub(super) fn submit(&mut self, mut request: Q, database: &Path) -> Q {
        request.set_database(database);
        request.set_after(None);
        self.request = request.clone();
        self.has_request = true;
        self.pending_due = None;
        request
    }

    /// When the pending typed request becomes due.
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.pending_due
    }

    /// Returns the pending request once its deadline has passed.
    pub(super) fn take_due(&mut self, now: Instant) -> Option<Q> {
        let due = self.pending_due?;
        if now < due {
            return None;
        }
        self.pending_due = None;
        Some(self.request.clone())
    }

    /// Drops a pending typed request without starting a job.
    pub(super) fn cancel_pending(&mut self) {
        self.pending_due = None;
    }

    /// Starts a fresh first page while keeping old rows until new ones arrive.
    pub(super) fn begin(&mut self, mut request: Q, database: &Path) -> (u64, Q) {
        request.set_database(database);
        request.set_after(None);
        self.request = request.clone();
        self.has_request = true;
        self.generation = self.generation.wrapping_add(1);
        self.pending_due = None;
        self.loading = true;
        self.error = None;
        self.progress = None;
        self.limit_reached = false;
        self.next = None;
        self.awaiting_replacement = !self.rows.is_empty();
        self.stale = self.awaiting_replacement;
        (self.generation, request)
    }

    /// Starts the next page when one is available.
    pub(super) fn begin_next(&mut self) -> Option<(u64, Q)> {
        if self.loading || self.rows.len() >= self.row_limit {
            return None;
        }
        let cursor = self.next.clone()?;
        let mut request = self.request.clone();
        request.set_after(Some(cursor));
        self.loading = true;
        self.error = None;
        Some((self.generation, request))
    }

    /// Replaces or appends a finished list page.
    pub(super) fn apply_page(&mut self, generation: u64, result: PageResult<R, Q::Cursor>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        match result {
            Ok((rows, total, next)) => self.finish_page_ok(rows, total, next),
            Err(error) => self.finish_page_err(error),
        }
        true
    }

    fn finish_page_ok(&mut self, rows: Vec<R>, total: u64, next: Option<Q::Cursor>) {
        if self.awaiting_replacement {
            Arc::make_mut(&mut self.rows).clear();
            self.awaiting_replacement = false;
            self.stale = false;
        }
        Arc::make_mut(&mut self.rows).extend(rows);
        self.total = Some(total);
        self.next = next;
    }

    fn finish_page_err(&mut self, error: FindGamesError) {
        self.error = Some(error);
        if self.awaiting_replacement {
            self.stale = true;
            self.awaiting_replacement = false;
        }
    }
}

impl PageList<FindGamesRequest, GameRow> {
    /// Appends one batch of game hits to the current page.
    pub(super) fn apply_hits(&mut self, generation: u64, hits: Vec<GameRow>) -> bool {
        if generation != self.generation {
            return false;
        }
        let limit = self.row_limit;
        if self.awaiting_replacement {
            Arc::make_mut(&mut self.rows).clear();
            self.total = None;
            self.awaiting_replacement = false;
            self.stale = false;
        }
        let stored = Arc::make_mut(&mut self.rows);
        stored.extend(hits);
        stored.truncate(limit);
        true
    }

    /// Stores newest condition scan progress.
    pub(super) fn apply_progress(&mut self, generation: u64, progress: FindGamesProgress) -> bool {
        if generation != self.generation {
            return false;
        }
        self.progress = Some(progress);
        true
    }

    /// Stores the total count reported separately from hits.
    pub(super) fn apply_count(&mut self, generation: u64, total: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        self.total = Some(total);
        true
    }

    /// Applies the finished game-search result.
    pub(super) fn finish_games(
        &mut self,
        generation: u64,
        result: Result<FindGamesResult, FindGamesError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        self.progress = None;
        match result {
            Ok(result) => self.finish_games_ok(result),
            Err(error) => self.finish_games_err(error),
        }
        true
    }

    fn finish_games_ok(&mut self, result: FindGamesResult) {
        if self.awaiting_replacement {
            Arc::make_mut(&mut self.rows).clear();
            self.total = None;
            self.awaiting_replacement = false;
            self.stale = false;
        }
        self.total = result.total.or(self.total);
        if result.next.is_some() && self.rows.len() >= self.row_limit {
            self.limit_reached = true;
            self.next = None;
        } else {
            self.next = result.next;
        }
    }

    fn finish_games_err(&mut self, error: FindGamesError) {
        self.error = Some(error);
        if self.awaiting_replacement {
            self.stale = true;
            self.awaiting_replacement = false;
        }
    }
}
