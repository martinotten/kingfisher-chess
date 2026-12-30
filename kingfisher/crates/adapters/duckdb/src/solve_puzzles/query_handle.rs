//! The owned read-only handle of one open puzzle database.

use std::path::PathBuf;
use std::sync::Mutex;

use duckdb::Connection;

use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleAnswer, NextPuzzleQuery, PuzzleDatabaseHandle, PuzzleFilter,
    SolvePuzzlesError,
};

use super::detect_schema::Schema;
use super::open_database::{self, FileIdentity, OpenedConnection};
use super::shuffle_cursor::shuffle_index;
use super::{find_matches, find_row};

enum MatchList {
    Modern { filter: PuzzleFilter, ids: Vec<u32> },
    Legacy { filter: PuzzleFilter, ids: Vec<i64> },
}

struct Inner {
    path: PathBuf,
    connection: Connection,
    schema: Schema,
    identity: FileIdentity,
    matches: Option<MatchList>,
}

/// A read-only puzzle database handle that caches the last match list.
pub(crate) struct DuckDbPuzzleHandle {
    inner: Mutex<Inner>,
}

impl DuckDbPuzzleHandle {
    pub(crate) fn new(
        path: PathBuf,
        connection: Connection,
        schema: Schema,
        identity: FileIdentity,
    ) -> Self {
        Self {
            inner: Mutex::new(Inner {
                path,
                connection,
                schema,
                identity,
                matches: None,
            }),
        }
    }
}

impl PuzzleDatabaseHandle for DuckDbPuzzleHandle {
    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
        cancel: &Cancel,
    ) -> Result<NextPuzzleAnswer, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        refresh_if_replaced(&mut guard)?;
        ensure_matches(&mut guard, query.filter, cancel)?;
        choose(&mut guard, query)
    }
}

fn refresh_if_replaced(inner: &mut Inner) -> Result<(), SolvePuzzlesError> {
    let current = open_database::current_identity(&inner.path)?;
    if current == inner.identity {
        return Ok(());
    }
    let OpenedConnection {
        connection,
        schema,
        identity,
    } = open_database::open_connection(&inner.path)?;
    inner.connection = connection;
    inner.schema = schema;
    inner.identity = identity;
    inner.matches = None;
    Ok(())
}

fn ensure_matches(
    inner: &mut Inner,
    filter: &PuzzleFilter,
    cancel: &Cancel,
) -> Result<(), SolvePuzzlesError> {
    let same = match &inner.matches {
        Some(MatchList::Modern {
            filter: current, ..
        })
        | Some(MatchList::Legacy {
            filter: current, ..
        }) => current == filter,
        None => false,
    };
    if same {
        return Ok(());
    }
    inner.matches = None;
    inner.matches = match inner.schema {
        Schema::Modern => Some(MatchList::Modern {
            filter: filter.clone(),
            ids: find_matches::modern(&inner.connection, &inner.path, filter, cancel)?,
        }),
        Schema::Legacy => Some(MatchList::Legacy {
            filter: filter.clone(),
            ids: find_matches::legacy(&inner.connection, &inner.path, filter, cancel)?,
        }),
    };
    Ok(())
}

fn choose(
    inner: &mut Inner,
    query: NextPuzzleQuery<'_>,
) -> Result<NextPuzzleAnswer, SolvePuzzlesError> {
    let Some(matches) = &inner.matches else {
        return Err(SolvePuzzlesError::DatabaseFailed(
            "the puzzle match list is missing".to_owned(),
        ));
    };
    match matches {
        MatchList::Modern { ids, .. } => {
            let count = ids.len() as u64;
            if query.cursor >= count {
                return Ok(NextPuzzleAnswer::Exhausted { match_count: count });
            }
            let index = shuffle_index(query.cursor, count, query.seed) as usize;
            let id = ids.get(index).copied().unwrap_or_default();
            let puzzle = find_row::modern(&inner.connection, &inner.path, id)?;
            Ok(NextPuzzleAnswer::Puzzle(NextPuzzle {
                puzzle,
                next_cursor: query.cursor.saturating_add(1),
            }))
        }
        MatchList::Legacy { ids, .. } => {
            let count = ids.len() as u64;
            if query.cursor >= count {
                return Ok(NextPuzzleAnswer::Exhausted { match_count: count });
            }
            let index = shuffle_index(query.cursor, count, query.seed) as usize;
            let id = ids.get(index).copied().unwrap_or_default();
            let puzzle = find_row::legacy(&inner.connection, &inner.path, id)?;
            Ok(NextPuzzleAnswer::Puzzle(NextPuzzle {
                puzzle,
                next_cursor: query.cursor.saturating_add(1),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kingfisher_app::solve_puzzles::{PuzzleFilter, Rating, RatingRange};
    use std::sync::Arc;
    use tempfile::tempdir;

    fn handle(connection: Connection, schema: Schema, path: PathBuf) -> DuckDbPuzzleHandle {
        let identity = open_database::current_identity(&path).unwrap();
        DuckDbPuzzleHandle::new(path, connection, schema, identity)
    }

    #[test]
    fn poisoned_lock_is_reused_and_missing_matches_are_reported() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("db.duckdb");
        std::fs::write(&path, b"not a database but a nonempty file").unwrap();
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE puzzles (
                    id INTEGER, fen VARCHAR, moves VARCHAR, rating INTEGER,
                    rating_deviation INTEGER, popularity INTEGER, nb_plays INTEGER
                 );
                 INSERT INTO puzzles VALUES
                    (1, 'fen', 'moves', 1200, 50, 10, 100);",
            )
            .unwrap();
        let handle = Arc::new(handle(connection, Schema::Legacy, path));
        let choose_inner = Arc::clone(&handle);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _inner = choose_inner.inner.lock().unwrap();
            panic!("poison the lock");
        }));
        assert!(result.is_err());
        let filter = PuzzleFilter::new(RatingRange {
            min: Rating::new(1000),
            max: Rating::new(2000),
        });
        let answer = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 1,
                    cursor: 0,
                },
                &Cancel::new(),
            )
            .unwrap();
        assert!(matches!(answer, NextPuzzleAnswer::Puzzle(_)));
        {
            let mut inner = handle.inner.lock().unwrap_or_else(|p| p.into_inner());
            inner.matches = None;
            let error = choose(
                &mut inner,
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 1,
                    cursor: 0,
                },
            )
            .unwrap_err();
            assert!(matches!(error, SolvePuzzlesError::DatabaseFailed(_)));
        }
    }
}
