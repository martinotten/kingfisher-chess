#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::*;

const FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

struct FakeHttp {
    responses: Mutex<VecDeque<Result<Vec<u8>, ExplorerError>>>,
    requests: Mutex<Vec<ExplorerRequest>>,
    cancelled: Mutex<bool>,
}

impl FakeHttp {
    fn new(responses: Vec<Result<Vec<u8>, ExplorerError>>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
            cancelled: Mutex::new(false),
        })
    }

    fn requests(&self) -> Vec<ExplorerRequest> {
        self.requests.lock().unwrap().clone()
    }

    fn set_cancelled(&self, value: bool) {
        *self.cancelled.lock().unwrap() = value;
    }
}

impl ExplorerHttp for FakeHttp {
    fn fetch(
        &self,
        request: ExplorerRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        let endpoint = request.endpoint;
        self.requests.lock().unwrap().push(request);
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(b"{}".to_vec()));
        let cancelled = *self.cancelled.lock().unwrap() || cancel.is_cancelled();
        Box::pin(async move {
            if cancelled {
                Err(ExplorerError::Cancelled)
            } else {
                response.map_err(|error| match error {
                    ExplorerError::Cancelled => ExplorerError::Cancelled,
                    ExplorerError::InvalidResponse { .. } => ExplorerError::InvalidResponse {
                        endpoint,
                        message: "bad".to_owned(),
                    },
                    other => other,
                })
            }
        })
    }
}

fn context(fen: &str) -> ExplorerContext<'_> {
    ExplorerContext {
        fen,
        token: None,
        now: Duration::ZERO,
    }
}

fn no_cancel() -> Cancel {
    Cancel::new()
}

#[test]
fn variant_speed_rating_and_color_names_match_the_api() {
    let variants = [
        (Variant::Standard, "standard"),
        (Variant::Chess960, "chess960"),
        (Variant::Crazyhouse, "crazyhouse"),
        (Variant::Antichess, "antichess"),
        (Variant::Atomic, "atomic"),
        (Variant::Horde, "horde"),
        (Variant::KingOfTheHill, "kingOfTheHill"),
        (Variant::RacingKings, "racingKings"),
        (Variant::ThreeCheck, "threeCheck"),
        (Variant::FromPosition, "fromPosition"),
    ];
    for (variant, text) in variants {
        assert_eq!(variant.as_str(), text);
    }
    let speeds = [
        (GameSpeed::UltraBullet, "ultraBullet"),
        (GameSpeed::Bullet, "bullet"),
        (GameSpeed::Blitz, "blitz"),
        (GameSpeed::Rapid, "rapid"),
        (GameSpeed::Classical, "classical"),
        (GameSpeed::Correspondence, "correspondence"),
    ];
    for (speed, text) in speeds {
        assert_eq!(speed.as_str(), text);
    }
    let ratings = [0, 1000, 1200, 1400, 1600, 1800, 2000, 2200, 2500];
    for value in ratings {
        let rating = Rating::from_value(value).unwrap();
        assert_eq!(rating.value(), value);
    }
    assert_eq!(Rating::from_value(1300), None);
    assert_eq!(PlayerColor::White.as_str(), "white");
    assert_eq!(PlayerColor::Black.as_str(), "black");
}

#[test]
fn endpoints_have_paths_labels_and_display() {
    assert_eq!(Endpoint::Lichess.as_str(), "lichess");
    assert_eq!(Endpoint::Player.as_str(), "player");
    assert_eq!(Endpoint::Masters.as_str(), "masters");
    assert_eq!(Endpoint::Lichess.label(), "Lichess games");
    assert_eq!(Endpoint::Player.label(), "Lichess games");
    assert_eq!(Endpoint::Masters.label(), "master games");
    assert_eq!(Endpoint::Player.to_string(), "player");
}

#[test]
fn year_month_validates_range_and_formats() {
    let month = YearMonth::new(2024, 3).unwrap();
    assert_eq!(month.year(), 2024);
    assert_eq!(month.month(), 3);
    assert_eq!(month.month_text(), "2024-03");
    assert_eq!(month.year_text(), "2024");
    assert_eq!(
        YearMonth::new(0, 1),
        Err(ExplorerError::InvalidOptions { field: "year" })
    );
    assert_eq!(
        YearMonth::new(10_000, 1),
        Err(ExplorerError::InvalidOptions { field: "year" })
    );
    assert_eq!(
        YearMonth::new(2024, 0),
        Err(ExplorerError::InvalidOptions { field: "month" })
    );
    assert_eq!(
        YearMonth::new(2024, 13),
        Err(ExplorerError::InvalidOptions { field: "month" })
    );
    assert!(YearMonth::new(1, 1).is_ok());
    assert!(YearMonth::new(9999, 12).is_ok());
}

#[test]
fn lichess_query_omits_unset_and_out_of_range_values() {
    assert_eq!(
        lichess_url(FEN, &LichessOptions::default()),
        format!(
            "{EXPLORER_BASE_URL}/lichess?fen=rnbqkbnr%2Fpppppppp%2F8%2F8%2F8%2F8%2FPPPPPPPP%2FRNBQKBNR+w+KQkq+-+0+1"
        )
    );
    let options = LichessOptions {
        variant: Some(Variant::Standard),
        speeds: Some(Vec::new()),
        ratings: Some(Vec::new()),
        since: None,
        until: None,
        moves: Some(9_007_199_254_740_992),
        top_games: Some(5),
        recent_games: Some(4),
        player: Some(String::new()),
        color: Some(PlayerColor::Black),
    };
    let url = lichess_url("8/8", &options);
    assert!(url.starts_with(&format!("{EXPLORER_BASE_URL}/lichess?")));
    assert!(url.contains("variant=standard"));
    assert!(!url.contains("speeds="));
    assert!(!url.contains("ratings="));
    assert!(!url.contains("moves="));
    assert!(!url.contains("topGames="));
    assert!(url.contains("recentGames=4"));
    assert!(!url.contains("player="));
    assert!(!url.contains("color="));
    assert!(!url.contains("since="));
    assert!(!url.contains("until="));
}

#[test]
fn lichess_query_includes_every_filter_and_player() {
    let options = LichessOptions {
        variant: Some(Variant::FromPosition),
        speeds: Some(vec![GameSpeed::Blitz, GameSpeed::Rapid]),
        ratings: Some(vec![Rating::R1600, Rating::R2500]),
        since: Some(YearMonth::new(2020, 1).unwrap()),
        until: Some(YearMonth::new(2021, 12).unwrap()),
        moves: Some(20),
        top_games: Some(4),
        recent_games: Some(0),
        player: Some("Magnus Carlsen".to_owned()),
        color: Some(PlayerColor::White),
    };
    assert_eq!(lichess_endpoint(&options), Endpoint::Player);
    let url = lichess_url("8/8", &options);
    assert!(url.starts_with(&format!("{EXPLORER_BASE_URL}/player?")));
    assert!(url.contains("fen=8%2F8"));
    assert!(url.contains("player=Magnus+Carlsen"));
    assert!(url.contains("color=white"));
    assert!(url.contains("variant=fromPosition"));
    assert!(url.contains("speeds=blitz%2Crapid"));
    assert!(url.contains("ratings=1600%2C2500"));
    assert!(url.contains("since=2020-01"));
    assert!(url.contains("until=2021-12"));
    assert!(url.contains("moves=20"));
    assert!(url.contains("topGames=4"));
    assert!(url.contains("recentGames=0"));
}

#[test]
fn player_without_color_selects_player_endpoint_but_omits_player_parameter() {
    let options = LichessOptions {
        player: Some("Alice".to_owned()),
        color: None,
        ..LichessOptions::default()
    };
    assert_eq!(lichess_endpoint(&options), Endpoint::Player);
    let url = lichess_url("8/8", &options);
    assert!(url.starts_with(&format!("{EXPLORER_BASE_URL}/player?")));
    assert!(!url.contains("player="));
    assert!(!url.contains("color="));
    let black = LichessOptions {
        color: Some(PlayerColor::Black),
        ..options
    };
    assert!(lichess_url("8/8", &black).contains("color=black"));
    let defaults = LichessOptions::react_defaults();
    assert_eq!(defaults.color, Some(PlayerColor::White));
    assert_eq!(defaults.speeds.as_ref().unwrap().len(), 5);
    assert_eq!(defaults.ratings.as_ref().unwrap().len(), 8);
    assert!(
        !defaults
            .speeds
            .as_ref()
            .unwrap()
            .contains(&GameSpeed::UltraBullet)
    );
}

#[test]
fn masters_query_uses_year_and_ranges() {
    assert_eq!(
        masters_url(FEN, &MastersOptions::default()),
        format!(
            "{EXPLORER_BASE_URL}/masters?fen=rnbqkbnr%2Fpppppppp%2F8%2F8%2F8%2F8%2FPPPPPPPP%2FRNBQKBNR+w+KQkq+-+0+1"
        )
    );
    let options = MastersOptions {
        since: Some(YearMonth::new(1999, 5).unwrap()),
        until: Some(YearMonth::new(2024, 6).unwrap()),
        moves: Some(15),
        top_games: Some(15),
    };
    let url = masters_url("8/8", &options);
    assert!(url.contains("since=1999"));
    assert!(!url.contains("05"));
    assert!(url.contains("until=2024"));
    assert!(url.contains("moves=15"));
    assert!(url.contains("topGames=15"));
    let omitted = MastersOptions {
        moves: Some(9_007_199_254_740_992),
        top_games: Some(16),
        ..MastersOptions::default()
    };
    let url = masters_url("8/8", &omitted);
    assert!(!url.contains("moves="));
    assert!(!url.contains("topGames="));
}

#[test]
fn token_redacts_debug_and_omits_empty_header() {
    let empty = ExplorerToken::new("");
    assert!(empty.is_empty());
    assert_eq!(empty.authorization_header(), None);
    assert_eq!(format!("{empty:?}"), "ExplorerToken(<redacted>)");
    let token = ExplorerToken::new("secret-token");
    assert!(!token.is_empty());
    assert_eq!(
        token.authorization_header(),
        Some("Bearer secret-token".to_owned())
    );
    assert!(!format!("{token:?}").contains("secret-token"));
}

#[test]
fn cache_respects_capacity_lru_and_expiry() {
    let mut cache = ExplorerCache::new(2, Duration::from_secs(10));
    assert!(cache.is_empty());
    let position = Position {
        white: 3.0,
        ..Position::default()
    };
    cache.insert("a".to_owned(), position.clone(), Duration::ZERO);
    cache.insert("b".to_owned(), Position::default(), Duration::ZERO);
    assert_eq!(cache.len(), 2);
    assert!(!cache.is_empty());
    assert_eq!(cache.get("a", Duration::from_secs(5)), Some(position));
    cache.insert("c".to_owned(), Position::default(), Duration::from_secs(5));
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get("b", Duration::from_secs(5)), None);
    assert!(cache.get("a", Duration::from_secs(5)).is_some());
    assert!(cache.get("c", Duration::from_secs(5)).is_some());
    assert_eq!(cache.get("a", Duration::from_secs(10)), None);
    assert_eq!(cache.len(), 1);
    cache.insert("d".to_owned(), Position::default(), Duration::ZERO);
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.get("d", Duration::ZERO), None);
}

#[test]
fn cache_replace_capacity_zero_and_saturating_expiry() {
    let mut cache = ExplorerCache::new(1, Duration::MAX);
    let first = Position {
        white: 1.0,
        ..Position::default()
    };
    let second = Position {
        white: 2.0,
        ..Position::default()
    };
    cache.insert("a".to_owned(), first, Duration::from_secs(1));
    cache.insert("a".to_owned(), second.clone(), Duration::from_secs(1));
    assert_eq!(cache.len(), 1);
    assert_eq!(
        cache.get("a", Duration::MAX - Duration::from_secs(1)),
        Some(second)
    );
    let mut empty = ExplorerCache::new(0, Duration::ZERO);
    empty.insert("a".to_owned(), Position::default(), Duration::ZERO);
    assert!(empty.is_empty());
    assert_eq!(empty.get("a", Duration::ZERO), None);
    let defaults = ExplorerCache::default();
    assert_eq!(defaults.capacity(), DEFAULT_CACHE_CAPACITY);
    assert_eq!(defaults.ttl(), DEFAULT_CACHE_TTL);
}

#[test]
fn token_helpers_accept_owned_and_borrowed_values() {
    let token = ExplorerToken::new(String::from("x"));
    assert_eq!(token.authorization_header().as_deref(), Some("Bearer x"));
    let from_str = ExplorerToken::new("y");
    assert_eq!(from_str.authorization_header().as_deref(), Some("Bearer y"));
}

#[tokio::test]
async fn lichess_fetch_parses_camel_case_json_and_uses_cache() {
    let body = br#"{
        "white": 10, "black": 20, "draws": 30,
        "moves": [{
            "uci": "e2e4", "san": "e4", "averageRating": 1800,
            "white": 1, "black": 2, "draws": 3,
            "opening": {"eco": "B00", "name": "King's Pawn"}
        }],
        "recentGames": [{
            "uci": "e2e4", "id": "abc", "winner": "white", "speed": "blitz",
            "mode": "rated", "black": {"name": "B", "rating": 1700},
            "white": {"name": "W", "rating": 1810}, "year": 2024, "month": "01"
        }],
        "topGames": [],
        "opening": {"eco": "A00", "name": "Start"}
    }"#;
    let source = FakeHttp::new(vec![Ok(body.to_vec())]);
    let mut explorer = Explorer::new(source.clone());
    let token = ExplorerToken::new("tok");
    let context = ExplorerContext {
        fen: "8/8",
        token: Some(&token),
        now: Duration::from_secs(1),
    };
    let options = LichessOptions::react_defaults();
    let position = explorer
        .lichess(context, &options, &no_cancel())
        .await
        .unwrap();
    assert_eq!(position.white, 10.0);
    assert_eq!(position.black, 20.0);
    assert_eq!(position.draws, 30.0);
    assert_eq!(position.moves[0].uci, "e2e4");
    assert_eq!(position.moves[0].average_rating, 1800.0);
    assert_eq!(position.moves[0].opening.as_ref().unwrap().eco, "B00");
    assert_eq!(position.recent_games.as_ref().unwrap()[0].black.name, "B");
    assert_eq!(position.recent_games.as_ref().unwrap()[0].year, 2024.0);
    assert_eq!(position.opening.as_ref().unwrap().name, "Start");
    let requests = source.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].endpoint, Endpoint::Lichess);
    assert_eq!(requests[0].token.as_ref(), Some(&token));
    assert!(
        requests[0]
            .url
            .starts_with(&format!("{EXPLORER_BASE_URL}/lichess?"))
    );

    let again = explorer
        .lichess(context, &options, &no_cancel())
        .await
        .unwrap();
    assert_eq!(again, position);
    assert_eq!(source.requests().len(), 1);
    assert_eq!(explorer.cache_mut().len(), 1);
    explorer.cache_mut().clear();
    assert_eq!(explorer.cache_mut().len(), 0);
}

#[tokio::test]
async fn masters_fetch_uses_masters_url_and_omits_empty_token() {
    let body = br#"{"white": 1, "moves": [], "topGames": null}"#;
    let source = FakeHttp::new(vec![Ok(body.to_vec())]);
    let mut explorer = Explorer::new(source.clone());
    let token = ExplorerToken::new("");
    let context = ExplorerContext {
        fen: "8/8",
        token: Some(&token),
        now: Duration::ZERO,
    };
    let position = explorer
        .masters(context, &MastersOptions::default(), &no_cancel())
        .await
        .unwrap();
    assert_eq!(position.white, 1.0);
    assert!(position.top_games.is_none());
    let requests = source.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].endpoint, Endpoint::Masters);
    assert_eq!(requests[0].token, None);
    assert!(
        requests[0]
            .url
            .starts_with(&format!("{EXPLORER_BASE_URL}/masters?"))
    );
}

#[tokio::test]
async fn missing_json_fields_use_defaults_and_non_object_fails() {
    let source = FakeHttp::new(vec![Ok(b"{}".to_vec()), Ok(b"not json".to_vec())]);
    let mut explorer = Explorer::new(source);
    let position = explorer
        .masters(context("8/8"), &MastersOptions::default(), &no_cancel())
        .await
        .unwrap();
    assert_eq!(position, Position::default());
    let error = explorer
        .masters(
            ExplorerContext {
                fen: "8/7",
                token: None,
                now: Duration::from_secs(1),
            },
            &MastersOptions::default(),
            &no_cancel(),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ExplorerError::InvalidResponse {
            endpoint: Endpoint::Masters,
            ..
        }
    ));
}

#[tokio::test]
async fn errors_propagate_and_invalid_bodies_are_not_cached() {
    let source = FakeHttp::new(vec![
        Err(ExplorerError::Offline {
            endpoint: Endpoint::Lichess,
        }),
        Ok(b"not json".to_vec()),
        Ok(b"{}".to_vec()),
    ]);
    let mut explorer = Explorer::with_cache(source.clone(), 4, Duration::from_secs(60));
    let options = LichessOptions::default();
    let error = explorer
        .lichess(context("8/8"), &options, &no_cancel())
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ExplorerError::Offline {
            endpoint: Endpoint::Lichess
        }
    ));
    let error = explorer
        .lichess(context("8/8"), &options, &no_cancel())
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ExplorerError::InvalidResponse {
            endpoint: Endpoint::Lichess,
            ..
        }
    ));
    assert_eq!(explorer.cache_mut().len(), 0);
    assert_eq!(
        explorer
            .lichess(context("8/8"), &options, &no_cancel())
            .await
            .unwrap(),
        Position::default()
    );
    assert_eq!(source.requests().len(), 3);
}

#[tokio::test]
async fn cache_expires_and_fetch_again_passes_new_context() {
    let source = FakeHttp::new(vec![
        Ok(br#"{"white":1}"#.to_vec()),
        Ok(br#"{"white":2}"#.to_vec()),
    ]);
    let mut explorer = Explorer::with_cache(source.clone(), 2, Duration::from_secs(10));
    let options = LichessOptions::default();
    let first = ExplorerContext {
        fen: "8/8",
        token: None,
        now: Duration::ZERO,
    };
    assert_eq!(
        explorer
            .lichess(first, &options, &no_cancel())
            .await
            .unwrap()
            .white,
        1.0
    );
    let same = ExplorerContext {
        fen: "8/8",
        token: None,
        now: Duration::from_secs(9),
    };
    assert_eq!(
        explorer
            .lichess(same, &options, &no_cancel())
            .await
            .unwrap()
            .white,
        1.0
    );
    let expired = ExplorerContext {
        fen: "8/8",
        token: None,
        now: Duration::from_secs(10),
    };
    assert_eq!(
        explorer
            .lichess(expired, &options, &no_cancel())
            .await
            .unwrap()
            .white,
        2.0
    );
    assert_eq!(source.requests().len(), 2);
}

#[tokio::test]
async fn cancelled_requests_do_not_call_the_port_or_use_the_cache() {
    let source = FakeHttp::new(vec![Ok(b"{}".to_vec()), Ok(b"{}".to_vec())]);
    let mut explorer = Explorer::new(source.clone());
    let cancel = Cancel::new();
    cancel.cancel();
    let error = explorer
        .lichess(context("8/8"), &LichessOptions::default(), &cancel)
        .await
        .unwrap_err();
    assert_eq!(error, ExplorerError::Cancelled);
    assert!(source.requests().is_empty());

    assert!(
        explorer
            .lichess(context("8/8"), &LichessOptions::default(), &no_cancel())
            .await
            .is_ok()
    );
    assert_eq!(
        explorer
            .lichess(context("8/8"), &LichessOptions::default(), &cancel)
            .await,
        Err(ExplorerError::Cancelled)
    );
    assert_eq!(source.requests().len(), 1);
}

#[tokio::test]
async fn port_cancellation_is_propagated() {
    let source = FakeHttp::new(vec![Err(ExplorerError::Cancelled)]);
    source.set_cancelled(true);
    let mut explorer = Explorer::new(source);
    assert_eq!(
        explorer
            .masters(context("8/8"), &MastersOptions::default(), &no_cancel())
            .await,
        Err(ExplorerError::Cancelled)
    );
}

#[test]
fn error_messages_identify_the_problem() {
    let cases = [
        (ExplorerError::InvalidOptions { field: "month" }, "month"),
        (
            ExplorerError::NotAllowed {
                endpoint: Endpoint::Lichess,
            },
            "disabled",
        ),
        (
            ExplorerError::Offline {
                endpoint: Endpoint::Masters,
            },
            "reached",
        ),
        (
            ExplorerError::TimedOut {
                endpoint: Endpoint::Masters,
            },
            "timed out",
        ),
        (
            ExplorerError::TooLarge {
                endpoint: Endpoint::Player,
            },
            "too large",
        ),
        (
            ExplorerError::RateLimited {
                endpoint: Endpoint::Lichess,
                retry_after: Some(Duration::from_secs(2)),
            },
            "rate limited",
        ),
        (
            ExplorerError::Unauthorized {
                endpoint: Endpoint::Player,
            },
            "token",
        ),
        (
            ExplorerError::Status {
                endpoint: Endpoint::Masters,
                status: 500,
            },
            "500",
        ),
        (ExplorerError::Cancelled, "cancelled"),
        (
            ExplorerError::Malformed {
                endpoint: Endpoint::Lichess,
            },
            "malformed",
        ),
        (
            ExplorerError::InvalidResponse {
                endpoint: Endpoint::Masters,
                message: "bad".to_owned(),
            },
            "bad",
        ),
    ];
    for (error, needle) in cases {
        assert!(error.to_string().contains(needle), "{error}");
    }
}
