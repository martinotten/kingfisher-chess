//! Shared paging state for the player and tournament lists.

use std::path::Path;

use super::describe_lists::{ListPlayersRequest, ListTournamentsRequest};
use super::error::FindGamesError;

/// A list request that can be positioned at a cursor and bound to a database.
pub(super) trait PagedRequest: Clone {
    /// Cursor type of this list.
    type Cursor: Clone;

    /// Binds the request to the state's database.
    fn set_database(&mut self, database: &Path);

    /// Positions the request after a cursor, or at the beginning.
    fn set_after(&mut self, cursor: Option<Self::Cursor>);
}

impl PagedRequest for ListPlayersRequest {
    type Cursor = super::describe_lists::PlayerCursor;

    fn set_database(&mut self, database: &Path) {
        self.database = database.to_path_buf();
    }

    fn set_after(&mut self, cursor: Option<Self::Cursor>) {
        self.after = cursor;
    }
}

impl PagedRequest for ListTournamentsRequest {
    type Cursor = super::describe_lists::TournamentCursor;

    fn set_database(&mut self, database: &Path) {
        self.database = database.to_path_buf();
    }

    fn set_after(&mut self, cursor: Option<Self::Cursor>) {
        self.after = cursor;
    }
}

/// Result of one page request: rows, total and the next cursor.
type PageResult<R, C> = Result<(Vec<R>, u64, Option<C>), FindGamesError>;

/// One paged list with loading, error and selection state.
#[derive(Clone, Debug)]
pub(super) struct PageList<Q: PagedRequest, R> {
    request: Option<Q>,
    rows: Vec<R>,
    total: Option<u64>,
    next: Option<Q::Cursor>,
    loading: bool,
    error: Option<FindGamesError>,
    generation: u64,
    selected: Option<usize>,
}

impl<Q: PagedRequest, R> Default for PageList<Q, R> {
    fn default() -> Self {
        Self {
            request: None,
            rows: Vec::new(),
            total: None,
            next: None,
            loading: false,
            error: None,
            generation: 0,
            selected: None,
        }
    }
}

impl<Q: PagedRequest, R> PageList<Q, R> {
    /// Current request.
    pub(super) fn request(&self) -> Option<&Q> {
        self.request.as_ref()
    }

    /// Loaded rows.
    pub(super) fn rows(&self) -> &[R] {
        &self.rows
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

    /// Selected row index.
    pub(super) fn selected(&self) -> Option<usize> {
        self.selected.filter(|index| *index < self.rows.len())
    }

    /// Selects a row and returns it.
    pub(super) fn select(&mut self, index: usize) -> Option<&R> {
        let row = self.rows.get(index)?;
        self.selected = Some(index);
        Some(row)
    }

    /// Clears the last error.
    pub(super) fn dismiss_error(&mut self) {
        self.error = None;
    }

    /// Starts a fresh first page and invalidates older results.
    pub(super) fn begin(&mut self, mut request: Q, database: &Path) -> (u64, Q) {
        request.set_database(database);
        request.set_after(None);
        self.request = Some(request.clone());
        self.generation = self.generation.wrapping_add(1);
        self.rows.clear();
        self.total = None;
        self.next = None;
        self.loading = true;
        self.error = None;
        self.selected = None;
        (self.generation, request)
    }

    /// Starts the next page when one is available.
    pub(super) fn begin_next(&mut self) -> Option<(u64, Q)> {
        if self.loading {
            return None;
        }
        let cursor = self.next.clone()?;
        let mut request = self.request.clone()?;
        request.set_after(Some(cursor));
        self.loading = true;
        self.error = None;
        Some((self.generation, request))
    }

    /// Applies a finished page. Returns whether it belongs to the current generation.
    pub(super) fn apply_page(&mut self, generation: u64, result: PageResult<R, Q::Cursor>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        match result {
            Ok((rows, total, next)) => {
                self.rows.extend(rows);
                self.total = Some(total);
                self.next = next;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }
}
