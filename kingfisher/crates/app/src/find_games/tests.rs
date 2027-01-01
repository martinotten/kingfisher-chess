#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::redundant_clone,
    reason = "tests drive a Tokio job slot and assert request shapes in one place"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kingfisher_domain::game_tree::GameTree;

use super::*;
use crate::filter_games::{BoardCondition, FilterError, GameFilter, PlayerFilter};

struct FakeFinder {
    events: Vec<FindGamesEvent>,
    result: Result<FindGamesResult, FindGamesError>,
    seen: Arc<Mutex<Vec<String>>>,
}

impl FindGamesPort for FakeFinder {
    fn find_games(&self, job: FindGamesJob<'_>) -> Result<FindGamesResult, FindGamesError> {
        self.seen.lock().unwrap().push("find".into());
        for event in &self.events {
            (job.on_event)(event.clone());
        }
        self.result.clone()
    }

    fn collect_games(&self, job: CollectGamesJob<'_>) -> Result<Vec<GameId>, FindGamesError> {
        let database = job.request.database.display();
        self.seen
            .lock()
            .unwrap()
            .push(format!("collect {database}"));
        Ok(vec![GameId(3)])
    }

    fn list_players(&self, _job: ListPlayersJob<'_>) -> Result<PlayerPage, FindGamesError> {
        Ok(PlayerPage {
            rows: vec![PlayerRow {
                name: "A".into(),
                highest_rating: Some(2000),
                games: 1,
            }],
            total: 1,
            next: None,
        })
    }

    fn list_tournaments(
        &self,
        _job: ListTournamentsJob<'_>,
    ) -> Result<TournamentPage, FindGamesError> {
        Ok(TournamentPage {
            rows: vec![TournamentRow {
                name: "E".into(),
                games: 2,
            }],
            total: 1,
            next: None,
        })
    }

    fn load_game(&self, _job: LoadGameJob<'_>) -> Result<GameTree, FindGamesError> {
        Ok(GameTree::new(
            kingfisher_domain::game_tree::StartPosition::standard(),
        ))
    }
}

fn request() -> FindGamesRequest {
    FindGamesRequest {
        database: PathBuf::from("/tmp/games.duckdb"),
        filter: GameFilter::default(),
        condition: None,
        order: GameOrder::default(),
        after: None,
        limit: 10,
    }
}

async fn next(updates: &mut Updates<FindGamesUpdate>) -> Option<FindGamesUpdate> {
    tokio::time::timeout(Duration::from_secs(1), updates.next())
        .await
        .expect("updates timed out")
}

#[tokio::test]
async fn hits_progress_count_and_result_are_reported_in_order() {
    let row = GameRow {
        id: GameId(4),
        white: Some("A".into()),
        white_rating: Some(2000),
        white_title: None,
        black: None,
        black_rating: None,
        black_title: None,
        event: None,
        site: None,
        round: None,
        date: None,
        result: kingfisher_domain::game_tree::Outcome::WhiteWins,
        time_control: None,
        ply_count: 2,
        matched_ply: Some(0),
    };
    let result = FindGamesResult {
        total: Some(1),
        returned: 1,
        next: Some(GameCursor {
            sort_key: 4,
            id: GameId(4),
        }),
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut flow = FindGamesFlow::new(Arc::new(FakeFinder {
        events: vec![
            FindGamesEvent::Progress(FindGamesProgress {
                scanned: 10,
                matched: 1,
            }),
            FindGamesEvent::Hits(vec![row.clone()]),
            FindGamesEvent::Count(1),
        ],
        result: Ok(result),
        seen: Arc::clone(&seen),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    assert_eq!(
        next(&mut updates).await,
        Some(FindGamesUpdate::Progress(FindGamesProgress {
            scanned: 10,
            matched: 1,
        }))
    );
    assert_eq!(
        next(&mut updates).await,
        Some(FindGamesUpdate::Hits(vec![row]))
    );
    assert_eq!(next(&mut updates).await, Some(FindGamesUpdate::Count(1)));
    assert_eq!(
        next(&mut updates).await,
        Some(FindGamesUpdate::Finished(Ok(result)))
    );
    assert_eq!(next(&mut updates).await, None);
    assert_eq!(seen.lock().unwrap().as_slice(), ["find"]);
}

#[test]
fn list_and_load_validate_requests_and_call_the_port() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let flow = FindGamesFlow::new(Arc::new(FakeFinder {
        events: Vec::new(),
        result: Ok(FindGamesResult::default()),
        seen,
    }));
    let cancel = crate::run_jobs::Cancel::new();
    let players = ListPlayersRequest::new(PathBuf::from("/tmp/games.duckdb"));
    let page = flow.list_players(&players, &cancel).unwrap();
    assert_eq!(page.total, 1);
    let tournaments = ListTournamentsRequest::new(PathBuf::from("/tmp/games.duckdb"));
    assert_eq!(
        flow.list_tournaments(&tournaments, &cancel).unwrap().total,
        1
    );
    let loaded = flow
        .load_game(
            &LoadGameRequest {
                database: PathBuf::from("/tmp/games.duckdb"),
                id: GameId(1),
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(loaded.main_line().count(), 1);
}

#[tokio::test]
async fn invalid_requests_are_rejected_before_work() {
    let mut flow = FindGamesFlow::new(Arc::new(FakeFinder {
        events: Vec::new(),
        result: Ok(FindGamesResult::default()),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    let cancel = crate::run_jobs::Cancel::new();
    let mut bad = request();
    bad.database = PathBuf::new();
    assert_eq!(
        flow.start(&tokio::runtime::Handle::current(), bad).err(),
        Some(FindGamesError::InvalidTarget)
    );
    let mut bad = request();
    bad.limit = 0;
    assert_eq!(
        flow.start(&tokio::runtime::Handle::current(), bad).err(),
        Some(FindGamesError::InvalidPageSize { max: MAX_PAGE_SIZE })
    );
    let mut bad = request();
    bad.filter.players.push(PlayerFilter::default());
    assert_eq!(
        flow.start(&tokio::runtime::Handle::current(), bad).err(),
        Some(FindGamesError::InvalidFilter(
            FilterError::EmptyPlayerFilter
        ))
    );
    let mut bad = request();
    bad.condition = Some(BoardCondition::Steps {
        relation: crate::filter_games::StepRelation::Together,
        steps: Vec::new(),
    });
    assert_eq!(
        flow.start(&tokio::runtime::Handle::current(), bad).err(),
        Some(FindGamesError::InvalidCondition(FilterError::EmptySteps))
    );
    let mut bad_players = ListPlayersRequest::new(PathBuf::from("/tmp/games.duckdb"));
    bad_players.limit = MAX_PAGE_SIZE + 1;
    assert!(matches!(
        flow.list_players(&bad_players, &cancel),
        Err(FindGamesError::InvalidPageSize { .. })
    ));
    bad_players = ListPlayersRequest::new(PathBuf::from("/tmp/games.duckdb"));
    bad_players.text = Some("  ".into());
    assert_eq!(
        flow.list_players(&bad_players, &cancel),
        Err(FindGamesError::EmptySearchText)
    );
    let mut bad_tournaments = ListTournamentsRequest::new(PathBuf::from("/tmp/games.duckdb"));
    bad_tournaments.database = PathBuf::new();
    assert_eq!(
        flow.list_tournaments(&bad_tournaments, &cancel),
        Err(FindGamesError::InvalidTarget)
    );
    let bad_load = LoadGameRequest {
        database: PathBuf::new(),
        id: GameId(1),
    };
    assert_eq!(
        flow.load_game(&bad_load, &cancel),
        Err(FindGamesError::InvalidTarget)
    );
}

#[test]
fn error_messages_name_the_problem() {
    let path = PathBuf::from("/tmp/d");
    let messages = [
        FindGamesError::InvalidTarget.to_string(),
        FindGamesError::InvalidPageSize { max: MAX_PAGE_SIZE }.to_string(),
        FindGamesError::InvalidFilter(FilterError::EmptyPlayerFilter).to_string(),
        FindGamesError::InvalidCondition(FilterError::EmptySteps).to_string(),
        FindGamesError::EmptySearchText.to_string(),
        FindGamesError::GameNotFound(GameId(3)).to_string(),
        FindGamesError::DatabaseNotFound(path.clone()).to_string(),
        FindGamesError::NotADatabase(path.clone()).to_string(),
        FindGamesError::EmptyDatabaseFile(path.clone()).to_string(),
        FindGamesError::OlderFormat(path.clone()).to_string(),
        FindGamesError::Locked(path.clone()).to_string(),
        FindGamesError::ReadOnlyFolder(path.clone()).to_string(),
        FindGamesError::DiskFull(path).to_string(),
        FindGamesError::Cancelled.to_string(),
        FindGamesError::DatabaseFailed("why".into()).to_string(),
    ];
    let needles = [
        "not valid",
        "between",
        "player",
        "steps",
        "empty",
        "3",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "cancelled",
        "why",
    ];
    for (message, needle) in messages.iter().zip(needles) {
        assert!(message.contains(needle), "{message} lacks {needle}");
    }
    assert!(validate_request::validate_find(&request()).is_ok());
}

#[test]
fn progress_event_converts_to_update() {
    let progress = FindGamesProgress {
        scanned: 3,
        matched: 1,
    };
    assert_eq!(
        FindGamesUpdate::from(FindGamesEvent::Progress(progress)),
        FindGamesUpdate::Progress(progress)
    );
}

#[tokio::test]
async fn cancelling_a_running_search_stops_the_slot() {
    let mut flow = FindGamesFlow::new(Arc::new(FakeFinder {
        events: Vec::new(),
        result: Ok(FindGamesResult::default()),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    let _updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    flow.cancel();
}

#[test]
fn collecting_checks_the_search_first() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let flow = FindGamesFlow::new(Arc::new(FakeFinder {
        events: Vec::new(),
        result: Err(FindGamesError::Cancelled),
        seen: Arc::clone(&seen),
    }));
    let cancel = crate::run_jobs::Cancel::new();
    assert_eq!(flow.collect(&request(), &cancel), Ok(vec![GameId(3)]));
    let nowhere = FindGamesRequest {
        database: PathBuf::new(),
        ..request()
    };
    assert_eq!(
        flow.collect(&nowhere, &cancel),
        Err(FindGamesError::InvalidTarget)
    );
    assert_eq!(*seen.lock().unwrap(), ["collect /tmp/games.duckdb"]);
}

#[test]
fn a_search_is_filtered_by_its_words_or_a_position() {
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    assert!(!state.is_filtered());
    let mut by_event = request();
    by_event.filter.event = Some("Club".into());
    state.submit_filter(by_event);
    assert!(state.is_filtered());
    let by_position = FindGamesRequest {
        condition: Some(PositionMatch::Exact.condition(&shakmaty::Chess::default())),
        ..request()
    };
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    state.submit_filter(by_position);
    assert!(state.is_filtered());
}
