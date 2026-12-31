//! Request and row traits used by every paged list.

use std::path::Path;

use super::super::describe_game::{FindGamesRequest, GameCursor, GameId, GameRow};
use super::super::describe_lists::{
    ListPlayersRequest, ListTournamentsRequest, PlayerCursor, PlayerRow, TournamentCursor,
    TournamentRow,
};

/// A list request that can be positioned at a cursor and bound to a database.
pub(in crate::find_games) trait PagedRequest: Clone + Default {
    /// Cursor type of this list.
    type Cursor: Clone;

    /// Binds the request to the state's database.
    fn set_database(&mut self, database: &Path);

    /// Positions the request after a cursor, or at the beginning.
    fn set_after(&mut self, cursor: Option<Self::Cursor>);
}

impl PagedRequest for ListPlayersRequest {
    type Cursor = PlayerCursor;

    fn set_database(&mut self, database: &Path) {
        self.database = database.to_path_buf();
    }

    fn set_after(&mut self, cursor: Option<Self::Cursor>) {
        self.after = cursor;
    }
}

impl PagedRequest for ListTournamentsRequest {
    type Cursor = TournamentCursor;

    fn set_database(&mut self, database: &Path) {
        self.database = database.to_path_buf();
    }

    fn set_after(&mut self, cursor: Option<Self::Cursor>) {
        self.after = cursor;
    }
}

impl PagedRequest for FindGamesRequest {
    type Cursor = GameCursor;

    fn set_database(&mut self, database: &Path) {
        self.database = database.to_path_buf();
    }

    fn set_after(&mut self, cursor: Option<Self::Cursor>) {
        self.after = cursor;
    }
}

/// Stable identity of a list row, kept across page loads and refreshes.
pub(in crate::find_games) trait RowKey: Clone {
    /// Selection key stored in the list state.
    type Key: Clone + std::fmt::Debug + PartialEq;

    /// Key of this row.
    fn key(&self) -> Self::Key;
}

impl RowKey for PlayerRow {
    type Key = String;

    fn key(&self) -> Self::Key {
        self.name.clone()
    }
}

impl RowKey for TournamentRow {
    type Key = String;

    fn key(&self) -> Self::Key {
        self.name.clone()
    }
}

impl RowKey for GameRow {
    type Key = GameId;

    fn key(&self) -> Self::Key {
        self.id
    }
}
