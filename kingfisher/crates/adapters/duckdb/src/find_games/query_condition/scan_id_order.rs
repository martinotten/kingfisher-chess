//! ID-ordered condition scanning with cursor bounds.

use duckdb::types::Value;
use kingfisher_app::find_games::{FindGamesError, FindGamesJob, FindGamesRequest, SortDirection};

use super::super::query_page::direction_sql;
use super::{ConditionSearch, ID_CHUNK_SPAN, ScanState, SearchQuery};
use crate::filter_games::build_game_filter;

#[derive(Clone, Copy)]
pub(super) struct IdBounds {
    pub(super) low_exclusive: u32,
    pub(super) upper: u32,
}

impl ConditionSearch<'_> {
    pub(super) fn scan_id_order(
        &self,
        job: &mut FindGamesJob<'_>,
        state: &mut ScanState,
    ) -> Result<(), FindGamesError> {
        let cutoff = self.search.cutoff;
        if cutoff == 0 {
            return Ok(());
        }
        match job.request.order.direction {
            SortDirection::Ascending => self.scan_ascending(job, state, cutoff),
            SortDirection::Descending => self.scan_descending(job, state, cutoff),
        }
    }

    fn scan_ascending(
        &self,
        job: &mut FindGamesJob<'_>,
        state: &mut ScanState,
        cutoff: u32,
    ) -> Result<(), FindGamesError> {
        let mut low = match job.request.after {
            Some(cursor) => {
                if cursor.id.0 >= u64::from(cutoff) {
                    return Ok(());
                }
                u32::try_from(cursor.id.0).unwrap_or(cutoff)
            }
            None => 0,
        };
        while low < cutoff && !state.stop {
            let high = low.saturating_add(ID_CHUNK_SPAN).min(cutoff);
            let query = self.id_range_sql(
                job.request,
                IdBounds {
                    low_exclusive: low,
                    upper: high,
                },
                SortDirection::Ascending,
            );
            self.scan_query(job, &query, state)?;
            low = high;
        }
        Ok(())
    }

    fn scan_descending(
        &self,
        job: &mut FindGamesJob<'_>,
        state: &mut ScanState,
        cutoff: u32,
    ) -> Result<(), FindGamesError> {
        let Some(mut upper) = descending_upper(job.request, cutoff) else {
            return Ok(());
        };
        loop {
            let low = upper.saturating_sub(ID_CHUNK_SPAN);
            let query = self.id_range_sql(
                job.request,
                IdBounds {
                    low_exclusive: low,
                    upper,
                },
                SortDirection::Descending,
            );
            self.scan_query(job, &query, state)?;
            if state.stop || low == 0 {
                return Ok(());
            }
            upper = low;
        }
    }
}

fn descending_upper(request: &FindGamesRequest, cutoff: u32) -> Option<u32> {
    let Some(cursor) = request.after else {
        return Some(cutoff);
    };
    if cursor.id.0 == 0 {
        return None;
    }
    let after = cursor.id.0 - 1;
    if after > u64::from(cutoff) {
        Some(cutoff)
    } else {
        u32::try_from(after).ok()
    }
}

impl ConditionSearch<'_> {
    pub(super) fn id_range_sql(
        &self,
        request: &FindGamesRequest,
        bounds: IdBounds,
        direction: SortDirection,
    ) -> SearchQuery {
        let mut filter = build_game_filter(&request.filter, "", self.search.fold);
        let mut params = Vec::new();
        let mut clauses = filter.clauses;
        params.append(&mut filter.params);
        clauses.push("id > ?".to_owned());
        params.push(Value::BigInt(i64::from(bounds.low_exclusive)));
        clauses.push("id <= ?".to_owned());
        params.push(Value::BigInt(i64::from(bounds.upper)));
        let sql = format!(
            "SELECT start_fen, moves, tag_names, tag_values, CAST(id AS BIGINT), \
             CAST(id AS BIGINT) AS sort_key \
             FROM games WHERE {} ORDER BY id {};",
            clauses.join(" AND "),
            direction_sql(direction)
        );
        SearchQuery { sql, params }
    }
}
