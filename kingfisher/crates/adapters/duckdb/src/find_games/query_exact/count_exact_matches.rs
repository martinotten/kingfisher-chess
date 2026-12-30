//! Counts all exact matches in bounded, parallel chunks.

use duckdb::params_from_iter;
use kingfisher_app::find_games::{FindGamesError, FindGamesEvent, FindGamesJob, FindGamesProgress};

use super::super::query_page::{check_cancel, database_error};
use super::super::replay_fields::ReplayFieldsOwned;
use super::replay_exact_row::count_matching_chunk;
use super::{CandidateQuery, ExactContext};

const SCAN_CHUNK: usize = 4_096;
const COUNT_CHUNK_SPAN: u32 = 65_536;

#[derive(Default)]
struct CountProgress {
    scanned: u64,
    matched: u64,
}

impl ExactContext<'_> {
    pub(super) fn count_all_matches(
        &self,
        job: &mut FindGamesJob<'_>,
    ) -> Result<u64, FindGamesError> {
        let mut progress = CountProgress::default();
        let mut low = 0_u32;
        while low < self.search.cutoff {
            check_cancel(job.cancel)?;
            let high = low.saturating_add(COUNT_CHUNK_SPAN).min(self.search.cutoff);
            let query = self.candidate_count_sql(job.request, low, high);
            self.count_range(job, &query, &mut progress)?;
            low = high;
        }
        Ok(progress.matched)
    }

    fn count_range(
        &self,
        job: &mut FindGamesJob<'_>,
        query: &CandidateQuery,
        progress: &mut CountProgress,
    ) -> Result<(), FindGamesError> {
        let mut statement = self
            .search
            .connection
            .prepare(&query.0)
            .map_err(database_error)?;
        let mut rows = statement
            .query(params_from_iter(query.1.iter()))
            .map_err(database_error)?;
        loop {
            check_cancel(job.cancel)?;
            let chunk = read_replay_chunk(&mut rows, job.cancel, SCAN_CHUNK)?;
            if chunk.is_empty() {
                return Ok(());
            }
            let matched = count_matching_chunk(self.target, &chunk, job.cancel)?;
            progress.scanned = progress.scanned.saturating_add(chunk.len() as u64);
            progress.matched = progress.matched.saturating_add(matched);
            (job.on_event)(FindGamesEvent::Progress(FindGamesProgress {
                scanned: progress.scanned,
                matched: progress.matched,
            }));
        }
    }
}

fn read_replay_chunk(
    rows: &mut duckdb::Rows<'_>,
    cancel: &kingfisher_app::run_jobs::Cancel,
    limit: usize,
) -> Result<Vec<ReplayFieldsOwned>, FindGamesError> {
    let mut chunk = Vec::with_capacity(limit);
    while chunk.len() < limit {
        check_cancel(cancel)?;
        let Some(row) = rows.next().map_err(database_error)? else {
            break;
        };
        chunk.push(ReplayFieldsOwned::read(row, 0).map_err(database_error)?);
    }
    Ok(chunk)
}
