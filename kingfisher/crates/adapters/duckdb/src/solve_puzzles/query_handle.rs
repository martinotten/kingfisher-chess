//! The owned read-only handle of one open puzzle database.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

use duckdb::arrow::array::UInt32Array;
use duckdb::{Connection, params};

use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleAnswer, NextPuzzleQuery, PuzzleDatabaseHandle, PuzzleFilter, PuzzleId,
    SolvePuzzlesError,
};

use super::detect_schema::{MapDatabase, Schema};
use super::open_database::{self, FileIdentity, OpenedConnection};
use super::shuffle_cursor::shuffle_index;
use super::{find_matches, find_row};

#[derive(Clone, Copy)]
enum MatchId {
    Modern(u32),
    Legacy(i64),
}

enum MatchIds {
    Modern {
        ids: Vec<u32>,
        excluded: BTreeSet<u32>,
    },
    Legacy {
        ids: Vec<i64>,
        excluded: BTreeSet<i64>,
    },
}

impl MatchIds {
    fn len(&self) -> usize {
        match self {
            Self::Modern { ids, .. } => ids.len(),
            Self::Legacy { ids, .. } => ids.len(),
        }
    }

    fn clear_excluded(&mut self) {
        match self {
            Self::Modern { excluded, .. } => excluded.clear(),
            Self::Legacy { excluded, .. } => excluded.clear(),
        }
    }

    fn get(&self, index: usize) -> Option<(MatchId, bool)> {
        match self {
            Self::Modern { ids, excluded } => ids
                .get(index)
                .map(|id| (MatchId::Modern(*id), excluded.contains(id))),
            Self::Legacy { ids, excluded } => ids
                .get(index)
                .map(|id| (MatchId::Legacy(*id), excluded.contains(id))),
        }
    }
}

struct MatchList {
    filter: PuzzleFilter,
    ids: MatchIds,
    known_exclude: BTreeSet<PuzzleId>,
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
        sync_excluded(&mut guard, query.exclude)?;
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
    let ids = match inner.schema {
        Schema::Modern => MatchIds::Modern {
            ids: find_matches::modern(&inner.connection, &inner.path, filter, cancel)?,
            excluded: BTreeSet::new(),
        },
        Schema::Legacy => MatchIds::Legacy {
            ids: find_matches::legacy(&inner.connection, &inner.path, filter, cancel)?,
            excluded: BTreeSet::new(),
        },
    };
    inner.matches = Some(MatchList {
        filter: filter.clone(),
        ids,
        known_exclude: BTreeSet::new(),
    });
    Ok(())
}

fn sync_excluded(inner: &mut Inner, exclude: &BTreeSet<PuzzleId>) -> Result<(), SolvePuzzlesError> {
    let Inner {
        path,
        connection,
        matches: Some(list),
        ..
    } = inner
    else {
        return Ok(());
    };
    let subset = list.known_exclude.is_subset(exclude);
    let new_keys: Vec<&PuzzleId> = if subset {
        exclude
            .iter()
            .filter(|key| !list.known_exclude.contains(*key))
            .collect()
    } else {
        reset_match_excluded(connection, path, list)?;
        exclude.iter().collect()
    };
    if new_keys.is_empty() {
        return Ok(());
    }
    match &mut list.ids {
        MatchIds::Modern { excluded, .. } => {
            translate_modern_excluded(
                connection,
                path,
                &mut ExcludedUpdate {
                    keys: &new_keys,
                    rows: excluded,
                },
            )?;
        }
        MatchIds::Legacy { excluded, .. } => {
            for key in &new_keys {
                if let Ok(id) = key.as_str().parse::<i64>() {
                    excluded.insert(id);
                }
            }
        }
    }
    for key in new_keys {
        list.known_exclude.insert(key.clone());
    }
    Ok(())
}

fn reset_match_excluded(
    connection: &Connection,
    path: &std::path::Path,
    list: &mut MatchList,
) -> Result<(), SolvePuzzlesError> {
    list.known_exclude.clear();
    list.ids.clear_excluded();
    if matches!(list.ids, MatchIds::Modern { .. }) {
        connection
            .execute_batch(
                "CREATE TEMP TABLE IF NOT EXISTS kingfisher_answered_keys (key VARCHAR);
                 DELETE FROM kingfisher_answered_keys;",
            )
            .or_database_error(path)?;
    }
    Ok(())
}

struct ExcludedUpdate<'a> {
    keys: &'a [&'a PuzzleId],
    rows: &'a mut BTreeSet<u32>,
}

fn translate_modern_excluded(
    connection: &Connection,
    path: &std::path::Path,
    update: &mut ExcludedUpdate<'_>,
) -> Result<(), SolvePuzzlesError> {
    connection
        .execute_batch("CREATE TEMP TABLE IF NOT EXISTS kingfisher_answered_keys (key VARCHAR);")
        .or_database_error(path)?;
    {
        let mut appender = connection
            .appender("kingfisher_answered_keys")
            .or_database_error(path)?;
        for key in update.keys {
            appender
                .append_row(params![key.as_str()])
                .or_database_error(path)?;
        }
        appender.flush().or_database_error(path)?;
    }
    connection
        .execute_batch(
            "CREATE OR REPLACE TEMP TABLE kingfisher_answered_ids AS
             SELECT p.id FROM puzzles p
             SEMI JOIN kingfisher_answered_keys a ON p.puzzle_key = a.key;",
        )
        .or_database_error(path)?;
    let mut statement = connection
        .prepare("SELECT id FROM kingfisher_answered_ids;")
        .or_database_error(path)?;
    let mut arrow = statement.query_arrow([]).or_database_error(path)?;
    for batch in &mut arrow {
        let Some(column) = batch.columns().first() else {
            continue;
        };
        let Some(array) = column.as_any().downcast_ref::<UInt32Array>() else {
            return Err(SolvePuzzlesError::DatabaseFailed(
                "puzzle id column is not UINTEGER".to_owned(),
            ));
        };
        for id in array.values().as_ref() {
            update.rows.insert(*id);
        }
    }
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
    let count = matches.ids.len() as u64;
    let mut cursor = query.cursor;
    while cursor < count {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let index = shuffle_index(cursor, count, query.seed) as usize;
        let Some((id, excluded)) = matches.ids.get(index) else {
            return Err(SolvePuzzlesError::DatabaseFailed(
                "the puzzle index is out of range".to_owned(),
            ));
        };
        if excluded {
            cursor = cursor.saturating_add(1);
            continue;
        }
        let puzzle = match id {
            MatchId::Modern(id) => find_row::modern(&inner.connection, &inner.path, id)?,
            MatchId::Legacy(id) => find_row::legacy(&inner.connection, &inner.path, id)?,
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

    fn modern_handle() -> (tempfile::TempDir, DuckDbPuzzleHandle, PuzzleFilter) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("modern.duckdb");
        std::fs::write(&path, b"not a database but a nonempty file").unwrap();
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE themes (id UINTEGER, name VARCHAR, puzzle_count UINTEGER);
                 INSERT INTO themes VALUES (0, 'mate', 1);
                 CREATE TABLE puzzles (
                    id UINTEGER, puzzle_key VARCHAR, fen VARCHAR, moves VARCHAR,
                    rating USMALLINT, rating_deviation USMALLINT, popularity INTEGER,
                    nb_plays UINTEGER, theme0 UBIGINT, theme1 UBIGINT,
                    theme2 UBIGINT, theme3 UBIGINT
                 );
                 INSERT INTO puzzles VALUES
                    (0, 'key-a', 'fen', 'moves', 1200, 50, 10, 100, 1, 0, 0, 0),
                    (1, 'key-b', 'fen', 'moves', 1200, 50, 10, 100, 0, 0, 0, 0);",
            )
            .unwrap();
        let filter = PuzzleFilter::new(RatingRange {
            min: Rating::new(1000),
            max: Rating::new(2000),
        });
        (dir, handle(connection, Schema::Modern, path), filter)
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
            assert!(sync_excluded(&mut inner, &BTreeSet::new()).is_ok());
        }
    }

    #[test]
    fn query_excludes_answered_keys_for_modern_and_legacy() {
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
        let reopened = handle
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
        assert!(matches!(reopened, NextPuzzleAnswer::Puzzle(_)));

        let (_dir, handle, filter) = modern_handle();
        let excluded = BTreeSet::from([PuzzleId::new("key-a")]);
        let mut seen = BTreeSet::new();
        let mut cursor = 0;
        loop {
            match handle
                .next_puzzle(
                    NextPuzzleQuery {
                        filter: &filter,
                        seed: 9,
                        cursor,
                        exclude: &excluded,
                    },
                    &Cancel::new(),
                )
                .unwrap()
            {
                NextPuzzleAnswer::Puzzle(next) => {
                    seen.insert(next.puzzle.id.clone());
                    cursor = next.next_cursor;
                }
                NextPuzzleAnswer::Exhausted { match_count } => {
                    assert_eq!(match_count, 2);
                    break;
                }
            }
        }
        assert_eq!(seen, BTreeSet::from([PuzzleId::new("key-b")]));
        // Extending the answered set translates only the new key into row ids.
        let both = BTreeSet::from([PuzzleId::new("key-a"), PuzzleId::new("key-b")]);
        let answer = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 9,
                    cursor: 0,
                    exclude: &both,
                },
                &Cancel::new(),
            )
            .unwrap();
        assert_eq!(answer, NextPuzzleAnswer::Exhausted { match_count: 2 });
        // Shrinking the excluded set resets the translated row ids and table.
        let answer = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 9,
                    cursor: 0,
                    exclude: &BTreeSet::new(),
                },
                &Cancel::new(),
            )
            .unwrap();
        assert!(matches!(answer, NextPuzzleAnswer::Puzzle(_)));
        // Replacing the excluded set with a different key of the same size resets it.
        let only_a = BTreeSet::from([PuzzleId::new("key-a")]);
        let _ = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 9,
                    cursor: 0,
                    exclude: &only_a,
                },
                &Cancel::new(),
            )
            .unwrap();
        let only_b = BTreeSet::from([PuzzleId::new("key-b")]);
        let answer = handle
            .next_puzzle(
                NextPuzzleQuery {
                    filter: &filter,
                    seed: 9,
                    cursor: 0,
                    exclude: &only_b,
                },
                &Cancel::new(),
            )
            .unwrap();
        assert_eq!(
            match answer {
                NextPuzzleAnswer::Puzzle(next) => next.puzzle.id,
                NextPuzzleAnswer::Exhausted { .. } => PuzzleId::new("exhausted"),
            },
            PuzzleId::new("key-a")
        );
    }

    #[test]
    fn choose_reports_cancellation_invalid_ids_and_bad_keys() {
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
        let list = inner.matches.as_mut().expect("matches");
        list.ids = MatchIds::Legacy {
            ids: Vec::new(),
            excluded: BTreeSet::new(),
        };
        assert_eq!(
            choose(&inner, query, &Cancel::new()).unwrap(),
            NextPuzzleAnswer::Exhausted { match_count: 0 }
        );
        assert!(matches!(
            sync_excluded(&mut inner, &BTreeSet::from([PuzzleId::new("1")])),
            Ok(())
        ));
        drop(inner);

        let (_dir, handle, filter) = modern_handle();
        let _ = handle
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
        let mut inner = handle.inner.lock().unwrap_or_else(|p| p.into_inner());
        let query = NextPuzzleQuery {
            filter: &filter,
            seed: 1,
            cursor: 0,
            exclude: &BTreeSet::new(),
        };
        let list = inner.matches.as_mut().expect("matches");
        list.ids = MatchIds::Modern {
            ids: vec![u32::MAX],
            excluded: BTreeSet::new(),
        };
        assert!(matches!(
            choose(&inner, query, &Cancel::new()),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
    }
}
