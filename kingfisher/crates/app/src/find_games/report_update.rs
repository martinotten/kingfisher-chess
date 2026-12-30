//! Updates reported by the find games flow.

use super::describe_game::{FindGamesEvent, FindGamesProgress, FindGamesResult};
use super::error::FindGamesError;

/// One update from a running game search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindGamesUpdate {
    /// A batch of page rows in order.
    Hits(Vec<super::describe_game::GameRow>),
    /// Newest progress counters while replaying a condition.
    Progress(FindGamesProgress),
    /// Total matching games, arriving separately from the page.
    Count(u64),
    /// The search finished with its result or error.
    Finished(Result<FindGamesResult, FindGamesError>),
}

impl From<FindGamesEvent> for FindGamesUpdate {
    fn from(event: FindGamesEvent) -> Self {
        match event {
            FindGamesEvent::Hits(rows) => Self::Hits(rows),
            FindGamesEvent::Progress(progress) => Self::Progress(progress),
            FindGamesEvent::Count(total) => Self::Count(total),
        }
    }
}
