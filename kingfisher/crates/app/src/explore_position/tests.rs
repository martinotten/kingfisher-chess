#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::redundant_clone,
    reason = "tests build fixtures and assert many cases in one place"
)]

use std::path::PathBuf;
use std::sync::Arc;

use shakmaty::Chess;

use super::*;
use crate::filter_games::{FilterError, GameFilter, PlayerFilter};

struct FakeExplorer {
    result: Result<PositionStats, ExplorePositionError>,
}

impl ExplorePositionPort for FakeExplorer {
    fn explore_position(
        &self,
        _job: ExplorePositionJob<'_>,
    ) -> Result<PositionStats, ExplorePositionError> {
        self.result.clone()
    }
}

fn request() -> ExplorePositionRequest {
    ExplorePositionRequest {
        database: PathBuf::from("/tmp/games.duckdb"),
        position: Chess::new(),
        filter: GameFilter::default(),
    }
}

#[test]
fn validation_and_exploration_call_the_port() {
    let stats = PositionStats {
        total: 2,
        moves: Vec::new(),
    };
    let flow = ExplorePositionFlow::new(Arc::new(FakeExplorer {
        result: Ok(stats.clone()),
    }));
    let cancel = Cancel::new();
    assert_eq!(flow.explore(&request(), &cancel).unwrap(), stats);
    let mut bad = request();
    bad.database = PathBuf::new();
    assert_eq!(
        flow.explore(&bad, &cancel),
        Err(ExplorePositionError::InvalidTarget)
    );
    let mut bad = request();
    bad.filter.players.push(PlayerFilter::default());
    assert_eq!(
        flow.explore(&bad, &cancel),
        Err(ExplorePositionError::InvalidFilter(
            FilterError::EmptyPlayerFilter
        ))
    );
}

#[test]
fn errors_are_described() {
    let path = PathBuf::from("/tmp/d");
    let errors = [
        ExplorePositionError::InvalidTarget,
        ExplorePositionError::InvalidFilter(FilterError::EmptyPlayerFilter),
        ExplorePositionError::DatabaseNotFound(path.clone()),
        ExplorePositionError::NotADatabase(path.clone()),
        ExplorePositionError::EmptyDatabaseFile(path.clone()),
        ExplorePositionError::OlderFormat(path.clone()),
        ExplorePositionError::Locked(path.clone()),
        ExplorePositionError::ReadOnlyFolder(path.clone()),
        ExplorePositionError::DiskFull(path.clone()),
        ExplorePositionError::Cancelled,
        ExplorePositionError::DatabaseFailed("why".into()),
    ];
    let needles = [
        "not valid",
        "player",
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
    for (error, needle) in errors.iter().zip(needles) {
        assert!(error.to_string().contains(needle), "{error}");
    }
}
