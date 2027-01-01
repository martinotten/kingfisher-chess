#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::redundant_clone,
    reason = "tests build fixtures and assert many cases in one place"
)]

mod list_players;
mod query_condition;
mod query_exact;
mod query_pages;
mod search_games;

use super::DuckDbFinder;
use crate::open_database::{OpenError, store_schema};
use crate::store_game::{self, StoredGame, StoredRow};
use duckdb::{Connection, params};
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter,
};
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesPort, FindGamesRequest, GameCursor,
    GameId, GameOrder, GameSort, ListPlayersJob, ListPlayersRequest, ListTournamentsJob,
    ListTournamentsRequest, LoadGameJob, LoadGameRequest, PlayerSort, SortDirection,
    TournamentSort,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::parse_pgn;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tempfile::tempdir;

fn create_games(path: &Path, pgns: &[&str], with_index: bool) -> Vec<u32> {
    let connection = Connection::open(path).unwrap();
    store_schema::create_schema(&connection, "Find", "").unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    let joined = pgns.join("\n\n");
    let stored_games: Vec<StoredGame> = parse_pgn(&joined)
        .into_iter()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .collect();
    let mut ids = Vec::new();
    let mut positions = Vec::new();
    for (index, stored) in stored_games.into_iter().enumerate() {
        let id = u32::try_from(index + 1).unwrap();
        ids.push(id);
        if with_index {
            for position in stored.positions().unwrap() {
                positions.push((position.hash, position.next_move, id));
            }
        }
        appender
            .append_row(params![
                id,
                stored.fingerprint,
                stored.white,
                stored.white_rating,
                stored.white_title,
                stored.black,
                stored.black_rating,
                stored.black_title,
                stored.event,
                stored.site,
                stored.round,
                stored.date,
                stored.date_key,
                stored.result(),
                stored.time_control,
                stored.ply_count,
                stored.start_fen,
                stored.moves,
                stored.tag_names,
                stored.tag_values,
                stored.movetext,
            ])
            .unwrap();
    }
    appender.flush().unwrap();
    drop(appender);
    if with_index {
        let mut positions_appender = store_schema::position_appender(&connection).unwrap();
        for (hash, next_move, game_id) in positions {
            positions_appender
                .append_row(params![
                    hash,
                    (next_move != 255).then_some(next_move),
                    game_id
                ])
                .unwrap();
        }
        positions_appender.flush().unwrap();
        connection
            .execute(
                "UPDATE db_info SET value = ? WHERE name = 'positions_through_game';",
                params![ids.last().copied().unwrap_or(0).to_string()],
            )
            .unwrap();
    }
    connection.execute_batch("CHECKPOINT;").unwrap();
    ids
}

// Read-only tests that use the same trivial database share one imported fixture per test binary.
struct SharedFixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn shared_simple_db() -> &'static Path {
    static SHARED: OnceLock<SharedFixture> = OnceLock::new();
    &SHARED
        .get_or_init(|| {
            let dir = tempdir().unwrap();
            let path = dir.path().join("shared-simple.duckdb");
            create_games(&path, &["[White \"A\"]\n\n1. e4 *"], false);
            SharedFixture { _dir: dir, path }
        })
        .path
}

fn request(database: &Path) -> FindGamesRequest {
    FindGamesRequest {
        database: database.to_path_buf(),
        filter: GameFilter::default(),
        condition: None,
        order: GameOrder::default(),
        after: None,
        limit: 100,
    }
}

fn run_find(
    request: &FindGamesRequest,
    cancel: &Cancel,
) -> Result<
    (
        kingfisher_app::find_games::FindGamesResult,
        Vec<FindGamesEvent>,
    ),
    FindGamesError,
> {
    let mut events = Vec::new();
    let result = DuckDbFinder::new().find_games(FindGamesJob {
        request,
        cancel,
        on_event: &mut |event| events.push(event),
    })?;
    Ok((result, events))
}

// Bulk page-walk matrices reuse one snapshot view; per-call open and handle release are covered separately.
fn run_find_with_search(
    search: &super::search_database::SearchDatabase,
    request: &FindGamesRequest,
    cancel: &Cancel,
) -> Result<
    (
        kingfisher_app::find_games::FindGamesResult,
        Vec<FindGamesEvent>,
    ),
    FindGamesError,
> {
    let mut events = Vec::new();
    let result = super::find_games_with_search(
        search,
        FindGamesJob {
            request,
            cancel,
            on_event: &mut |event| events.push(event),
        },
    )?;
    Ok((result, events))
}

fn hits(events: &[FindGamesEvent]) -> Vec<kingfisher_app::find_games::GameRow> {
    events
        .iter()
        .filter_map(|event| match event {
            FindGamesEvent::Hits(rows) => Some(rows.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn append_stored(appender: &mut duckdb::Appender<'_>, stored: &StoredGame, id: u32) {
    appender
        .append_row(params![
            id,
            stored.fingerprint,
            stored.white,
            stored.white_rating,
            stored.white_title,
            stored.black,
            stored.black_rating,
            stored.black_title,
            stored.event,
            stored.site,
            stored.round,
            stored.date,
            stored.date_key,
            stored.result(),
            stored.time_control,
            stored.ply_count,
            stored.start_fen,
            stored.moves,
            stored.tag_names,
            stored.tag_values,
            stored.movetext,
        ])
        .unwrap();
}

fn position_after(movetext: &str) -> shakmaty::Chess {
    let tree = kingfisher_domain::parse_pgn::parse_game(movetext).tree;
    let id = tree.main_line().last().unwrap();
    tree.node(id).unwrap().position().clone()
}

fn walk_all_pages_with(
    search: &super::search_database::SearchDatabase,
    base: &FindGamesRequest,
    limit: usize,
) -> (Option<u64>, Vec<kingfisher_app::find_games::GameRow>) {
    let mut rows = Vec::new();
    let mut after = None;
    let mut first_total = None;
    let mut pages = 0usize;
    loop {
        let mut req = base.clone();
        req.limit = limit;
        req.after = after;
        let (result, events) = run_find_with_search(search, &req, &Cancel::new()).unwrap();
        if pages == 0 {
            first_total = result.total;
            assert!(result.total.is_some());
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, FindGamesEvent::Count(_)))
            );
        } else {
            assert_eq!(result.total, None);
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, FindGamesEvent::Count(_)))
            );
        }
        let page = hits(&events);
        assert_eq!(page.len(), result.returned);
        rows.extend(page);
        after = result.next;
        pages += 1;
        if after.is_none() {
            break;
        }
        assert!(pages < 10_000);
    }
    (first_total, rows)
}

fn all_orders() -> Vec<GameOrder> {
    let sorts = [
        GameSort::Id,
        GameSort::Date,
        GameSort::WhiteElo,
        GameSort::BlackElo,
        GameSort::AverageElo,
        GameSort::PlyCount,
    ];
    let mut orders = Vec::new();
    for sort in sorts {
        for direction in [SortDirection::Ascending, SortDirection::Descending] {
            orders.push(GameOrder { sort, direction });
        }
    }
    orders
}
