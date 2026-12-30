//! Appends parsed puzzles, theme masks and metadata to the new database.

use std::collections::HashMap;
use std::path::Path;

use duckdb::{Connection, params};
use kingfisher_app::import_puzzles::ImportPuzzlesError;
use kingfisher_app::run_jobs::Cancel;

use super::describe_schema::{MAX_THEMES, PUZZLE_COLUMNS, map_database, write_info};
use super::parse_batch::PuzzleRow;

struct StoredPuzzle {
    id: u32,
    row: PuzzleRow,
    masks: [u64; 4],
}

/// Writes batches into the temporary database and tracks themes and ratings.
pub(crate) struct PuzzleWriter<'a> {
    connection: &'a Connection,
    path: &'a Path,
    next_id: u32,
    min_rating: Option<u16>,
    max_rating: Option<u16>,
    theme_ids: HashMap<String, usize>,
    theme_names: Vec<String>,
    theme_counts: Vec<u64>,
}

impl<'a> PuzzleWriter<'a> {
    pub(crate) fn new(connection: &'a Connection, path: &'a Path) -> Self {
        Self {
            connection,
            path,
            next_id: 0,
            min_rating: None,
            max_rating: None,
            theme_ids: HashMap::new(),
            theme_names: Vec::new(),
            theme_counts: Vec::new(),
        }
    }

    pub(crate) fn write_rows(
        &mut self,
        rows: &[PuzzleRow],
        cancel: &Cancel,
    ) -> Result<(), ImportPuzzlesError> {
        if rows.is_empty() {
            return Ok(());
        }
        if cancel.is_cancelled() {
            return Err(ImportPuzzlesError::Cancelled);
        }
        let stored = self.prepare_rows(rows)?;
        self.connection
            .execute_batch("BEGIN TRANSACTION;")
            .map_err(|error| map_database(self.path, &error))?;
        let result = self.append_rows(&stored, cancel);
        match result {
            Ok(()) => {
                self.connection
                    .execute_batch("COMMIT;")
                    .map_err(|error| map_database(self.path, &error))?;
                self.next_id = self
                    .next_id
                    .saturating_add(u32::try_from(stored.len()).unwrap_or(u32::MAX));
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn prepare_rows(
        &mut self,
        rows: &[PuzzleRow],
    ) -> Result<Vec<StoredPuzzle>, ImportPuzzlesError> {
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let id = self.next_id.saturating_add(out.len() as u32);
            let masks = self.theme_masks(row)?;
            self.track_rating(row.rating);
            out.push(StoredPuzzle {
                id,
                row: row.clone(),
                masks,
            });
        }
        Ok(out)
    }

    fn theme_masks(&mut self, row: &PuzzleRow) -> Result<[u64; 4], ImportPuzzlesError> {
        let mut masks = [0_u64; 4];
        for name in &row.themes {
            let theme_id = self.theme_id(name)?;
            let word = theme_id / 64;
            let bit = theme_id % 64;
            if let Some(slot) = masks.get_mut(word) {
                *slot |= 1_u64 << bit;
            }
            if let Some(count) = self.theme_counts.get_mut(theme_id) {
                *count = count.saturating_add(1);
            }
        }
        Ok(masks)
    }

    fn theme_id(&mut self, name: &str) -> Result<usize, ImportPuzzlesError> {
        if let Some(&id) = self.theme_ids.get(name) {
            return Ok(id);
        }
        let id = self.theme_names.len();
        if id >= MAX_THEMES {
            return Err(ImportPuzzlesError::DatabaseFailed(
                "the puzzle file has too many distinct themes".to_owned(),
            ));
        }
        self.theme_names.push(name.to_owned());
        self.theme_counts.push(0);
        self.theme_ids.insert(name.to_owned(), id);
        Ok(id)
    }

    fn track_rating(&mut self, rating: u16) {
        self.min_rating = Some(
            self.min_rating
                .map_or(rating, |current| current.min(rating)),
        );
        self.max_rating = Some(
            self.max_rating
                .map_or(rating, |current| current.max(rating)),
        );
    }

    fn append_rows(
        &self,
        stored: &[StoredPuzzle],
        cancel: &Cancel,
    ) -> Result<(), ImportPuzzlesError> {
        let mut appender = self
            .connection
            .appender_with_columns("puzzles", PUZZLE_COLUMNS)
            .map_err(|error| map_database(self.path, &error))?;
        for item in stored {
            if cancel.is_cancelled() {
                return Err(ImportPuzzlesError::Cancelled);
            }
            let [m0, m1, m2, m3] = item.masks;
            appender
                .append_row(params![
                    item.id,
                    item.row.key,
                    item.row.fen,
                    item.row.moves,
                    item.row.rating,
                    item.row.rating_deviation,
                    item.row.popularity,
                    item.row.nb_plays,
                    m0,
                    m1,
                    m2,
                    m3,
                ])
                .map_err(|error| map_database(self.path, &error))?;
        }
        appender
            .flush()
            .map_err(|error| map_database(self.path, &error))
    }

    pub(crate) fn finish(&self) -> Result<(), ImportPuzzlesError> {
        for (index, name) in self.theme_names.iter().enumerate() {
            let count = self.theme_counts.get(index).copied().unwrap_or(0);
            let id = u32::try_from(index).unwrap_or(u32::MAX);
            let count = u32::try_from(count).unwrap_or(u32::MAX);
            self.connection
                .execute(
                    "INSERT INTO themes (id, name, puzzle_count) VALUES (?, ?, ?);",
                    params![id, name, count],
                )
                .map_err(|error| map_database(self.path, &error))?;
        }
        write_info(
            self.connection,
            self.path,
            "format_version",
            &super::describe_schema::PUZZLE_FORMAT_VERSION.to_string(),
        )?;
        write_info(self.connection, self.path, "kind", "puzzles")?;
        write_info(
            self.connection,
            self.path,
            "puzzle_count",
            &self.next_id.to_string(),
        )?;
        write_info(
            self.connection,
            self.path,
            "min_rating",
            &self.min_rating.unwrap_or(0).to_string(),
        )?;
        write_info(
            self.connection,
            self.path,
            "max_rating",
            &self.max_rating.unwrap_or(0).to_string(),
        )?;
        self.connection
            .execute_batch("CHECKPOINT;")
            .map_err(|error| map_database(self.path, &error))
    }
}
