//! The numbers of all games a search finds.

use kingfisher_app::find_games::{
    CollectGamesJob, FindGamesError, FindGamesEvent, FindGamesJob, FindGamesRequest, GameId,
    GameOrder, GameSort, SortDirection,
};

use super::find_games_with_search;
use super::query_page::query_keys;
use super::search_database::SearchDatabase;

/// Games found with a board condition are read in pages of this size.
const PAGE: usize = 10_000;

pub(super) fn collect_games(
    search: &SearchDatabase,
    job: &CollectGamesJob<'_>,
) -> Result<Vec<GameId>, FindGamesError> {
    let mut request = FindGamesRequest {
        order: GameOrder {
            sort: GameSort::Id,
            direction: SortDirection::Ascending,
        },
        after: None,
        ..job.request.clone()
    };
    if request.condition.is_some() {
        request.limit = PAGE;
        return collect_pages(search, request, job);
    }
    request.limit = u32::MAX as usize;
    let keys = crate::filter_games::interruptible(
        &search.connection,
        job.cancel,
        || query_keys(search, &request, job.cancel, None),
        || FindGamesError::Cancelled,
    )?;
    let games = keys.into_iter().map(|(id, _)| GameId(u64::from(id)));
    Ok(games.collect())
}

/// Goes through the pages of a search whose size `request` names.
pub(super) fn collect_pages(
    search: &SearchDatabase,
    mut request: FindGamesRequest,
    job: &CollectGamesJob<'_>,
) -> Result<Vec<GameId>, FindGamesError> {
    let mut games = Vec::new();
    loop {
        let mut on_event = |event| {
            if let FindGamesEvent::Hits(rows) = event {
                games.extend(rows.iter().map(|row| row.id));
            }
        };
        let page = find_games_with_search(
            search,
            FindGamesJob {
                request: &request,
                cancel: job.cancel,
                on_event: &mut on_event,
            },
        )?;
        request.after = page.next;
        if request.after.is_none() {
            return Ok(games);
        }
    }
}
