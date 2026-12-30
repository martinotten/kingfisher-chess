#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::sync::Arc;
use std::time::Duration;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::explore_online::{
    Endpoint, Explorer, ExplorerContext, ExplorerError, ExplorerHttp, ExplorerRequest,
    ExplorerToken, LichessOptions, MastersOptions, PlayerColor, YearMonth,
};
use kingfisher_app::run_jobs::Cancel;

use super::{ExplorerClient, map_error};
use crate::allow_network::RequestError;
use crate::allow_network::tests::{Reply, TestServer};

fn context(token: Option<&ExplorerToken>) -> ExplorerContext<'_> {
    ExplorerContext {
        fen: "8/8 w - - 0 1",
        token,
        now: Duration::ZERO,
    }
}

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_explorer_functions() {
    let server = TestServer::start(|_, _| Reply::ok("{}")).await;
    let http = server.client(NetworkPermission::new(false));
    let client = Arc::new(ExplorerClient::new(http));
    let mut explorer = Explorer::new(client.clone());
    let options = LichessOptions {
        player: Some("alice".to_owned()),
        color: Some(PlayerColor::Black),
        ..LichessOptions::default()
    };
    let error = explorer
        .lichess(context(None), &options, &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(
        error,
        ExplorerError::NotAllowed {
            endpoint: Endpoint::Player
        }
    );
    let error = explorer
        .masters(context(None), &MastersOptions::default(), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(
        error,
        ExplorerError::NotAllowed {
            endpoint: Endpoint::Masters
        }
    );
    let error = client
        .fetch(
            ExplorerRequest {
                endpoint: Endpoint::Lichess,
                url: "https://explorer.lichess.org/lichess?fen=8%2F8".to_owned(),
                token: None,
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        error,
        ExplorerError::NotAllowed {
            endpoint: Endpoint::Lichess
        }
    );
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn lichess_explorer_sends_url_headers_and_returns_body() {
    let body = br#"{"white":1,"black":2,"draws":3,"moves":[{"uci":"e2e4","san":"e4"}]}"#;
    let server = TestServer::start(|_, _| Reply::ok(body.to_vec())).await;
    let permission = NetworkPermission::default();
    let client = Arc::new(ExplorerClient::new(server.client(permission)));
    let mut explorer = Explorer::new(client);
    let token = ExplorerToken::new("secret");
    let options = LichessOptions {
        variant: Some(kingfisher_app::explore_online::Variant::Standard),
        since: Some(YearMonth::new(2023, 4).unwrap()),
        top_games: Some(2),
        ..LichessOptions::default()
    };
    let position = explorer
        .lichess(context(Some(&token)), &options, &Cancel::new())
        .await
        .unwrap();
    assert_eq!(position.white, 1.0);
    assert_eq!(position.moves[0].san, "e4");
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert!(requests[0].path.starts_with("/lichess?fen=8%2F8+w+-+-+0+1"));
    assert!(requests[0].path.contains("variant=standard"));
    assert!(requests[0].path.contains("since=2023-04"));
    assert!(requests[0].path.contains("topGames=2"));
    assert_eq!(requests[0].header("accept"), Some("application/json"));
    assert_eq!(requests[0].header("authorization"), Some("Bearer secret"));
}

#[tokio::test]
async fn masters_explorer_omits_empty_token_and_returns_parsed_response() {
    let server = TestServer::start(|_, _| Reply::ok(br#"{"draws":7}"#)).await;
    let client = Arc::new(ExplorerClient::new(
        server.client(NetworkPermission::default()),
    ));
    let mut explorer = Explorer::new(client);
    let empty = ExplorerToken::new("");
    let position = explorer
        .masters(
            context(Some(&empty)),
            &MastersOptions::default(),
            &Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(position.draws, 7.0);
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].path.starts_with("/masters?fen="));
    assert_eq!(requests[0].header("authorization"), None);
    assert_eq!(requests[0].header("accept"), Some("application/json"));
}

#[tokio::test]
async fn http_failures_map_to_explorer_errors() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/401" => Reply::status(401),
        "/sona" => Reply::status(500),
        "/limited" => Reply::status(429),
        _ => Reply::ok("not json"),
    })
    .await;
    let client = Arc::new(ExplorerClient::new(
        server.client(NetworkPermission::default()),
    ));
    let request = |path: &str| ExplorerRequest {
        endpoint: Endpoint::Lichess,
        url: format!("https://explorer.lichess.org{path}"),
        token: None,
    };
    assert_eq!(
        client
            .fetch(request("/401"), Cancel::new())
            .await
            .unwrap_err(),
        ExplorerError::Unauthorized {
            endpoint: Endpoint::Lichess
        }
    );
    assert_eq!(
        client
            .fetch(request("/sona"), Cancel::new())
            .await
            .unwrap_err(),
        ExplorerError::Status {
            endpoint: Endpoint::Lichess,
            status: 500
        }
    );
    assert_eq!(
        client
            .fetch(request("/limited"), Cancel::new())
            .await
            .unwrap_err(),
        ExplorerError::RateLimited {
            endpoint: Endpoint::Lichess,
            retry_after: None
        }
    );
    assert_eq!(
        client
            .fetch(
                ExplorerRequest {
                    endpoint: Endpoint::Lichess,
                    url: "http://explorer.lichess.org/not-https".to_owned(),
                    token: None,
                },
                Cancel::new(),
            )
            .await
            .unwrap_err(),
        ExplorerError::Malformed {
            endpoint: Endpoint::Lichess
        }
    );
    let mut explorer = Explorer::new(client);
    let error = explorer
        .masters(
            ExplorerContext {
                fen: "8/8",
                token: None,
                now: Duration::ZERO,
            },
            &MastersOptions::default(),
            &Cancel::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ExplorerError::InvalidResponse { .. }));
    assert_eq!(server.requests().len(), 4);
}

#[test]
fn all_request_errors_map_to_distinct_explorer_errors() {
    let endpoint = Endpoint::Masters;
    let cases = [
        (
            RequestError::NotAllowed,
            ExplorerError::NotAllowed { endpoint },
        ),
        (RequestError::Offline, ExplorerError::Offline { endpoint }),
        (RequestError::TimedOut, ExplorerError::TimedOut { endpoint }),
        (
            RequestError::RateLimited {
                retry_after: Some(Duration::from_secs(3)),
            },
            ExplorerError::RateLimited {
                endpoint,
                retry_after: Some(Duration::from_secs(3)),
            },
        ),
        (
            RequestError::Status(401),
            ExplorerError::Unauthorized { endpoint },
        ),
        (
            RequestError::Status(503),
            ExplorerError::Status {
                endpoint,
                status: 503,
            },
        ),
        (RequestError::TooLarge, ExplorerError::TooLarge { endpoint }),
        (RequestError::Cancelled, ExplorerError::Cancelled),
        (
            RequestError::Malformed,
            ExplorerError::Malformed { endpoint },
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(map_error(endpoint, &input), expected);
    }
}

#[test]
fn explorer_client_debug_is_not_required_but_requests_are_redacted() {
    let request = ExplorerRequest {
        endpoint: Endpoint::Lichess,
        url: "https://explorer.lichess.org/x".to_owned(),
        token: Some(ExplorerToken::new("hidden")),
    };
    let debug = format!("{request:?}");
    assert!(!debug.contains("hidden"));
    assert!(debug.contains("redacted"));
}
