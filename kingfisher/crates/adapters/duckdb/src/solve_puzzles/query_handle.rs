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

struct MatchList {
    filter: PuzzleFilter,
    schema: Schema,
    matches: find_matches::Matches,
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
        choose(&guard, query, cancel)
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
    if inner
        .matches
        .as_ref()
        .is_some_and(|matches| matches.filter == *filter)
    {
        return Ok(());
    }
    inner.matches = None;
    let matches = match inner.schema {
        Schema::Modern => find_matches::modern(&inner.connection, &inner.path, filter, cancel)?,
        Schema::Legacy => find_matches::legacy(&inner.connection, &inner.path, filter, cancel)?,
    };
    inner.matches = Some(MatchList {
        filter: filter.clone(),
        schema: inner.schema,
        matches,
    });
    Ok(())
}

fn choose(
    inner: &Inner,
    query: NextPuzzleQuery<'_>,
    cancel: &Cancel,
) -> Result<NextPuzzleAnswer, SolvePuzzlesError> {
    let Some(matches) = &inner.matches else {
        return Err(SolvePuzzlesError::DatabaseFailed(
            "the puzzle match list is missing".to_owned(),
        ));
    };
    let count = matches.matches.ids.len() as u64;
    let mut cursor = query.cursor;
    while cursor < count {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let index = shuffle_index(cursor, count, query.seed) as usize;
        let Some(id) = matches.matches.ids.get(index).copied() else {
            return Err(SolvePuzzlesError::DatabaseFailed(
                "the puzzle index is out of range".to_owned(),
            ));
        };
        let Some(key) = matches.matches.keys.get(index) else {
            return Err(SolvePuzzlesError::DatabaseFailed(
                "the puzzle key is missing".to_owned(),
            ));
        };
        if query.exclude.contains(key) {
            cursor = cursor.saturating_add(1);
            continue;
        }
        let puzzle = match matches.schema {
            Schema::Modern => {
                let id = u32::try_from(id).map_err(|_| {
                    SolvePuzzlesError::DatabaseFailed("the puzzle id is out of range".to_owned())
                })?;
                find_row::modern(&inner.connection, &inner.path, id)?
            }
            Schema::Legacy => find_row::legacy(&inner.connection, &inner.path, id)?,
        };
        return Ok(NextPuzzleAnswer::Puzzle(NextPuzzle {
            puzzle,
            next_cursor: cursor.saturating_add(1),
        }));
    }
    Ok(NextPuzzleAnswer::Exhausted { match_count: count })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "unit tests build small fixtures and assert directly"
    )]
    use super::*;
    use kingfisher_app::solve_puzzles::{PuzzleFilter, PuzzleId, Rating, RatingRange};
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use tempfile::tempdir;

    fn handle(connection: Connection, schema: Schema, path: PathBuf) -> DuckDbPuzzleHandle {
        let identity = open_database::current_identity(&path).unwrap();
        DuckDbPuzzleHandle::new(path, connection, schema, identity)
    }

    fn legacy_handle() -> (tempfile::TempDir, DuckDbPuzzleHandle, PuzzleFilter) {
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
        let filter = PuzzleFilter::new(RatingRange {
            min: Rating::new(1000),
            max: Rating::new(2000),
        });
        (dir, handle(connection, Schema::Legacy, path), filter)
    }

    #[test]
    fn poisoned_lock_is_reused_and_missing_matches_are_reported() {
        let (_dir, handle, filter) = legacy_handle();
        let handle = Arc::new(handle);
        let choose_inner = Arc::clone(&handle);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _inner = choose_inner.inner.lock().unwrap();
            panic!("poison the lock");
        }));
        assert!(result.is_err());
        let answer = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 1,
                    cursor: 0,
                    exclude: &BTreeSet::new(),
                },
                &Cancel::new(),
            )
            .unwrap();
        assert!(matches!(answer, NextPuzzleAnswer::Puzzle(_)));
        {
            let mut inner = handle.inner.lock().unwrap_or_else(|p| p.into_inner());
            inner.matches = None;
            let error = choose(
                &inner,
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 1,
                    cursor: 0,
                    exclude: &BTreeSet::new(),
                },
                &Cancel::new(),
            )
            .unwrap_err();
            assert!(matches!(error, SolvePuzzlesError::DatabaseFailed(_)));
        }
    }

    #[test]
    fn query_excludes_answered_keys_without_returning_a_puzzle() {
        let (_dir, handle, filter) = legacy_handle();
        let excluded = BTreeSet::from([PuzzleId::new("1")]);
        let answer = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 1,
                    cursor: 0,
                    exclude: &excluded,
                },
                &Cancel::new(),
            )
            .unwrap();
        assert_eq!(answer, NextPuzzleAnswer::Exhausted { match_count: 1 });
    }

    #[test]
    fn choose_reports_cancellation_missing_keys_and_invalid_ids() {
        let (_dir, handle, filter) = legacy_handle();
        let answer = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 1,
                    cursor: 0,
                    exclude: &BTreeSet::new(),
                },
                &Cancel::new(),
            )
            .unwrap();
        assert!(matches!(answer, NextPuzzleAnswer::Puzzle(_)));
        let mut inner = handle.inner.lock().unwrap_or_else(|p| p.into_inner());
        let query = NextPuzzleQuery {
            filter: &filter,
            seed: 1,
            cursor: 0,
            exclude: &BTreeSet::new(),
        };
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(
            choose(&inner, query, &cancel).unwrap_err(),
            SolvePuzzlesError::Cancelled
        );
        {
            let matches = inner.matches.as_mut().expect("match list was built");
            matches.matches.keys = find_matches::KeyStore {
                bytes: Vec::new(),
                ends: Vec::new(),
            };
        }
        assert!(matches!(
            choose(&inner, query, &Cancel::new()),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
        {
            let matches = inner.matches.as_mut().expect("match list was built");
            matches.matches.keys = find_matches::KeyStore {
                bytes: b"1".to_vec(),
                ends: vec![1],
            };
            matches.schema = Schema::Modern;
            matches.matches.ids = vec![-1];
        }
        assert!(matches!(
            choose(&inner, query, &Cancel::new()),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
    }
}
