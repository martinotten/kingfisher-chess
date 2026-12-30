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
use shakmaty::Chess;
use shakmaty::uci::UciMove;

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

use super::*;

fn start() -> Chess {
    Chess::default()
}

fn expected_move(uci: &str) -> shakmaty::Move {
    UciMove::from_ascii(uci.as_bytes())
        .unwrap()
        .to_move(&start())
        .unwrap()
}

struct FakeHttp {
    responses: Mutex<VecDeque<Result<Vec<u8>, ExplorerError>>>,
    requests: Mutex<Vec<ExplorerRequest>>,
}

impl FakeHttp {
    fn new(responses: Vec<Result<Vec<u8>, ExplorerError>>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn requests(&self) -> Vec<ExplorerRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl ExplorerHttp for FakeHttp {
    fn fetch(
        &self,
        request: ExplorerRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        let endpoint = request.endpoint;
        self.requests.lock().unwrap().push(request);
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(b"{}".to_vec()));
        Box::pin(async move {
            response.map_err(|error| match error {
                ExplorerError::InvalidResponse { message, .. } => {
                    ExplorerError::InvalidResponse { endpoint, message }
                }
                other => other,
            })
        })
    }
}

fn context<'a>(position: &'a Chess, token: Option<&'a ExplorerToken>) -> ExplorerContext<'a> {
    ExplorerContext {
        position,
        token,
        now: Duration::ZERO,
    }
}

fn context_at<'a>(
    position: &'a Chess,
    token: Option<&'a ExplorerToken>,
    now: Duration,
) -> ExplorerContext<'a> {
    ExplorerContext {
        position,
        token,
        now,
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
    let position = start();
    let encoded = "rnbqkbnr%2Fpppppppp%2F8%2F8%2F8%2F8%2FPPPPPPPP%2FRNBQKBNR+w+KQkq+-+0+1";
    assert_eq!(
        lichess_url(&position, &LichessOptions::default()),
        format!("{EXPLORER_BASE_URL}/lichess?fen={encoded}")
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
    let url = lichess_url(&position, &options);
    assert!(url.starts_with(&format!("{EXPLORER_BASE_URL}/lichess?")));
    assert!(url.contains("variant=standard"));
    assert!(!url.contains("speeds="));
    assert!(!url.contains("ratings="));
    assert!(!url.contains("moves="));
    assert!(!url.contains("topGames="));
    assert!(url.contains("recentGames=4"));
    assert!(!url.contains("player="));
    assert!(!url.contains("color="));
}

#[test]
fn lichess_query_includes_every_filter_and_player() {
    let position = start();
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
    let url = lichess_url(&position, &options);
    assert!(url.starts_with(&format!("{EXPLORER_BASE_URL}/player?")));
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
    let position = start();
    let options = LichessOptions {
        player: Some("Alice".to_owned()),
        color: None,
        ..LichessOptions::default()
    };
    assert_eq!(lichess_endpoint(&options), Endpoint::Player);
    let url = lichess_url(&position, &options);
    assert!(url.starts_with(&format!("{EXPLORER_BASE_URL}/player?")));
    assert!(!url.contains("player="));
    assert!(!url.contains("color="));
    let black = LichessOptions {
        color: Some(PlayerColor::Black),
        ..options
    };
    assert!(lichess_url(&position, &black).contains("color=black"));
    let defaults = LichessOptions::database_panel();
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
    let position = start();
    let encoded = "rnbqkbnr%2Fpppppppp%2F8%2F8%2F8%2F8%2FPPPPPPPP%2FRNBQKBNR+w+KQkq+-+0+1";
    assert_eq!(
        masters_url(&position, &MastersOptions::default()),
        format!("{EXPLORER_BASE_URL}/masters?fen={encoded}")
    );
    let options = MastersOptions {
        since: Some(YearMonth::new(1999, 5).unwrap()),
        until: Some(YearMonth::new(2024, 6).unwrap()),
        moves: Some(15),
        top_games: Some(15),
    };
    let url = masters_url(&position, &options);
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
    let url = masters_url(&position, &omitted);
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
        white: 3,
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
        white: 1,
        ..Position::default()
    };
    let second = Position {
        white: 2,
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

#[tokio::test]
async fn lichess_fetch_parses_integer_counts_moves_and_uses_cache() {
    let body = br#"{
        "white": 10, "black": 20, "draws": 30,
        "moves": [{
            "uci": "e2e4", "san": "e4", "averageRating": 1800,
            "white": 1, "black": 2, "draws": 3,
            "opening": {"eco": "B00", "name": "King's Pawn"}
        }, {"uci": "e2e5", "san": "illegal"}, null],
        "recentGames": [{
            "uci": "e2e4", "id": "abc", "winner": "white", "speed": "blitz",
            "mode": "rated", "black": {"name": "B", "rating": 1700},
            "white": {"name": "W", "rating": 1810}, "year": 2024, "month": "01"
        }],
        "recentGamesNull": null,
        "topGames": [],
        "opening": {"eco": "A00", "name": "Start"}
    }"#;
    let source = FakeHttp::new(vec![Ok(body.to_vec())]);
    let mut explorer = Explorer::new(source.clone());
    let position = start();
    let token = ExplorerToken::new("tok");
    let ctx = context_at(&position, Some(&token), Duration::from_secs(1));
    let options = LichessOptions::database_panel();
    let position_data = explorer.lichess(ctx, &options, &no_cancel()).await.unwrap();
    assert_eq!(position_data.white, 10);
    assert_eq!(position_data.black, 20);
    assert_eq!(position_data.draws, 30);
    assert_eq!(position_data.moves.len(), 1);
    assert_eq!(position_data.moves[0].chess_move, expected_move("e2e4"));
    assert_eq!(position_data.moves[0].average_rating, 1800);
    assert_eq!(position_data.moves[0].opening.as_ref().unwrap().eco, "B00");
    assert_eq!(
        position_data.recent_games.as_ref().unwrap()[0].black.name,
        "B"
    );
    assert_eq!(position_data.recent_games.as_ref().unwrap()[0].year, 2024);
    assert_eq!(
        position_data.recent_games.as_ref().unwrap()[0].chess_move,
        expected_move("e2e4")
    );
    assert_eq!(position_data.opening.as_ref().unwrap().name, "Start");
    let requests = source.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].endpoint, Endpoint::Lichess);
    assert_eq!(requests[0].token.as_ref(), Some(&token));
    let again = explorer
        .lichess(
            context_at(&position, Some(&token), Duration::from_secs(1)),
            &options,
            &no_cancel(),
        )
        .await
        .unwrap();
    assert_eq!(again, position_data);
    assert_eq!(source.requests().len(), 1);
    assert_eq!(explorer.cache_mut().len(), 1);
    explorer.cache_mut().clear();
    assert_eq!(explorer.cache_mut().len(), 0);
}

#[test]
fn null_fields_never_fail_the_answer_and_illegal_moves_are_skipped() {
    let body = br#"{
        "opening": null,
        "white": null, "draws": null, "black": null,
        "moves": [null, {"uci": null, "san": null, "white": null, "opening": null},
                  {"uci": "g1f3", "san": "Nf3", "averageOpponentRating": 1500, "white": null}],
        "topGames": [null, {"uci": "e2e4", "year": null, "white": null, "black": null, "month": null}],
        "recentGames": null
    }"#;
    let position = start();
    let parsed = parse_position::parse_position(Endpoint::Player, body, &position).unwrap();
    assert_eq!(parsed.white, 0);
    assert_eq!(parsed.draws, 0);
    assert_eq!(parsed.moves.len(), 1);
    assert_eq!(parsed.moves[0].chess_move, expected_move("g1f3"));
    assert_eq!(parsed.moves[0].average_rating, 1500);
    assert_eq!(parsed.moves[0].san, "Nf3");
    let top = parsed.top_games.unwrap();
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].year, 0);
    assert_eq!(top[0].black.rating, 0);
    assert_eq!(top[0].month, "");
    assert_eq!(parsed.recent_games, None);
}

#[tokio::test]
async fn masters_fetch_uses_masters_url_and_omits_empty_token() {
    let body = br#"{"white": 1, "moves": [], "topGames": null}"#;
    let source = FakeHttp::new(vec![Ok(body.to_vec())]);
    let mut explorer = Explorer::new(source.clone());
    let position = start();
    let token = ExplorerToken::new("");
    let data = explorer
        .masters(
            context(&position, Some(&token)),
            &MastersOptions::default(),
            &no_cancel(),
        )
        .await
        .unwrap();
    assert_eq!(data.white, 1);
    assert!(data.top_games.is_none());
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
    let position = start();
    let source = FakeHttp::new(vec![Ok(b"{}".to_vec()), Ok(b"not json".to_vec())]);
    let mut explorer = Explorer::new(source);
    let data = explorer
        .masters(
            context(&position, None),
            &MastersOptions::default(),
            &no_cancel(),
        )
        .await
        .unwrap();
    assert_eq!(data, Position::default());
    explorer.cache_mut().clear();
    let error = explorer
        .masters(
            context(&position, None),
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
    let position = start();
    let source = FakeHttp::new(vec![
        Err(ExplorerError::Request(RequestError::Offline)),
        Ok(b"not json".to_vec()),
        Ok(b"{}".to_vec()),
    ]);
    let mut explorer = Explorer::with_cache(source.clone(), 4, Duration::from_secs(60));
    let options = LichessOptions::default();
    let error = explorer
        .lichess(context(&position, None), &options, &no_cancel())
        .await
        .unwrap_err();
    assert_eq!(error, ExplorerError::Request(RequestError::Offline));
    let error = explorer
        .lichess(context(&position, None), &options, &no_cancel())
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
            .lichess(context(&position, None), &options, &no_cancel())
            .await
            .unwrap(),
        Position::default()
    );
    assert_eq!(source.requests().len(), 3);
}

#[tokio::test]
async fn cache_expires_and_fetch_again_passes_new_context() {
    let position = start();
    let source = FakeHttp::new(vec![
        Ok(br#"{"white":1}"#.to_vec()),
        Ok(br#"{"white":2}"#.to_vec()),
    ]);
    let mut explorer = Explorer::with_cache(source.clone(), 2, Duration::from_secs(10));
    let options = LichessOptions::default();
    assert_eq!(
        explorer
            .lichess(
                context_at(&position, None, Duration::ZERO),
                &options,
                &no_cancel()
            )
            .await
            .unwrap()
            .white,
        1
    );
    assert_eq!(
        explorer
            .lichess(
                context_at(&position, None, Duration::from_secs(9)),
                &options,
                &no_cancel()
            )
            .await
            .unwrap()
            .white,
        1
    );
    assert_eq!(
        explorer
            .lichess(
                context_at(&position, None, Duration::from_secs(10)),
                &options,
                &no_cancel()
            )
            .await
            .unwrap()
            .white,
        2
    );
    assert_eq!(source.requests().len(), 2);
}

#[tokio::test]
async fn cancelled_requests_do_not_call_the_port_or_use_the_cache() {
    let position = start();
    let source = FakeHttp::new(vec![Ok(b"{}".to_vec()), Ok(b"{}".to_vec())]);
    let mut explorer = Explorer::new(source.clone());
    let cancel = Cancel::new();
    cancel.cancel();
    let error = explorer
        .lichess(
            context(&position, None),
            &LichessOptions::default(),
            &cancel,
        )
        .await
        .unwrap_err();
    assert_eq!(error, ExplorerError::Request(RequestError::Cancelled));
    assert!(source.requests().is_empty());
    assert!(
        explorer
            .lichess(
                context(&position, None),
                &LichessOptions::default(),
                &no_cancel()
            )
            .await
            .is_ok()
    );
    assert_eq!(
        explorer
            .lichess(
                context(&position, None),
                &LichessOptions::default(),
                &cancel
            )
            .await,
        Err(ExplorerError::Request(RequestError::Cancelled))
    );
    assert_eq!(source.requests().len(), 1);
}

#[tokio::test]
async fn port_cancellation_is_propagated() {
    let position = start();
    let source = FakeHttp::new(vec![Err(ExplorerError::Request(RequestError::Cancelled))]);
    let mut explorer = Explorer::new(source);
    assert_eq!(
        explorer
            .masters(
                context(&position, None),
                &MastersOptions::default(),
                &no_cancel()
            )
            .await,
        Err(ExplorerError::Request(RequestError::Cancelled))
    );
}

#[test]
fn error_messages_identify_the_problem() {
    let cases = [
        (ExplorerError::InvalidOptions { field: "month" }, "month"),
        (ExplorerError::Request(RequestError::NotAllowed), "disabled"),
        (ExplorerError::Request(RequestError::Offline), "reached"),
        (ExplorerError::Request(RequestError::TimedOut), "timed out"),
        (ExplorerError::Request(RequestError::TooLarge), "too large"),
        (
            ExplorerError::Request(RequestError::RateLimited { retry_after: None }),
            "rate limited",
        ),
        (ExplorerError::Request(RequestError::Status(429)), "429"),
        (ExplorerError::Request(RequestError::Cancelled), "cancelled"),
        (ExplorerError::Request(RequestError::Malformed), "malformed"),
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
