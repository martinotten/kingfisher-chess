#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::sync::Arc;
use std::time::Duration;

use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::explore_online::{
    Endpoint, Explorer, ExplorerContext, ExplorerError, ExplorerHttp, ExplorerRequest,
    ExplorerToken, LichessOptions, MastersOptions, PlayerColor, YearMonth,
};
use kingfisher_app::run_jobs::Cancel;
use shakmaty::Chess;

use super::ExplorerClient;
use crate::allow_network::tests::{Reply, TestServer};

fn context<'a>(position: &'a Chess, token: Option<&'a ExplorerToken>) -> ExplorerContext<'a> {
    ExplorerContext {
        position,
        token,
        now: Duration::ZERO,
    }
}

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_explorer_functions() {
    let server = TestServer::start(|_, _| Reply::ok("{}")).await;
    let client = Arc::new(ExplorerClient::new(
        server.client(NetworkPermission::new(false)),
    ));
    let mut explorer = Explorer::new(client.clone());
    let position = Chess::default();
    let options = LichessOptions {
        player: Some("alice".to_owned()),
        color: Some(PlayerColor::Black),
        ..LichessOptions::default()
    };
    assert_eq!(
        explorer
            .lichess(context(&position, None), &options, &Cancel::new())
            .await,
        Err(ExplorerError::Request(RequestError::NotAllowed))
    );
    assert_eq!(
        explorer
            .masters(
                context(&position, None),
                &MastersOptions::default(),
                &Cancel::new()
            )
            .await,
        Err(ExplorerError::Request(RequestError::NotAllowed))
    );
    assert_eq!(
        client
            .fetch(
                ExplorerRequest {
                    endpoint: Endpoint::Lichess,
                    url: "https://explorer.lichess.org/lichess?fen=8%2F8".to_owned(),
                    token: None,
                },
                Cancel::new(),
            )
            .await,
        Err(ExplorerError::Request(RequestError::NotAllowed))
    );
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn lichess_explorer_sends_url_headers_and_returns_parsed_body() {
    let body = br#"{"white":1,"black":2,"draws":3,"moves":[{"uci":"e2e4","san":"e4","averageRating":1800}]}"#;
    let server = TestServer::start(|_, _| Reply::ok(body.to_vec())).await;
    let client = Arc::new(ExplorerClient::new(
        server.client(NetworkPermission::default()),
    ));
    let mut explorer = Explorer::new(client);
    let position = Chess::default();
    let token = ExplorerToken::new("secret");
    let options = LichessOptions {
        variant: Some(kingfisher_app::explore_online::Variant::Standard),
        since: Some(YearMonth::new(2023, 4).unwrap()),
        top_games: Some(2),
        ..LichessOptions::default()
    };
    let data = explorer
        .lichess(context(&position, Some(&token)), &options, &Cancel::new())
        .await
        .unwrap();
    assert_eq!(data.white, 1);
    assert_eq!(data.moves[0].san, "e4");
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert!(requests[0].path.starts_with("/lichess?fen=rnbqkbnr"));
    assert!(requests[0].path.contains("variant=standard"));
    assert!(requests[0].path.contains("since=2023-04"));
    assert!(requests[0].path.contains("topGames=2"));
    assert_eq!(requests[0].header("accept"), Some("application/json"));
    assert_eq!(requests[0].header("authorization"), Some("Bearer secret"));
}

#[tokio::test]
async fn masters_explorer_omits_empty_token_and_returns_integer_counts() {
    let server = TestServer::start(|_, _| Reply::ok(br#"{"draws":7}"#)).await;
    let client = Arc::new(ExplorerClient::new(
        server.client(NetworkPermission::default()),
    ));
    let mut explorer = Explorer::new(client);
    let position = Chess::default();
    let empty = ExplorerToken::new("");
    let data = explorer
        .masters(
            context(&position, Some(&empty)),
            &MastersOptions::default(),
            &Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(data.draws, 7);
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].path.starts_with("/masters?fen="));
    assert_eq!(requests[0].header("authorization"), None);
    assert_eq!(requests[0].header("accept"), Some("application/json"));
}

#[tokio::test]
async fn http_failures_map_through_the_shared_vocabulary() {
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
        ExplorerError::Request(RequestError::Status(401))
    );
    assert_eq!(
        client
            .fetch(request("/sona"), Cancel::new())
            .await
            .unwrap_err(),
        ExplorerError::Request(RequestError::Status(500))
    );
    assert_eq!(
        client
            .fetch(request("/limited"), Cancel::new())
            .await
            .unwrap_err(),
        ExplorerError::Request(RequestError::RateLimited { retry_after: None })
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
        ExplorerError::Request(RequestError::Malformed)
    );
    let mut explorer = Explorer::new(client);
    let position = Chess::default();
    let error = explorer
        .masters(
            context(&position, None),
            &MastersOptions::default(),
            &Cancel::new(),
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
    assert_eq!(server.requests().len(), 4);
}

#[test]
fn requests_are_redacted_in_debug_output() {
    let request = ExplorerRequest {
        endpoint: Endpoint::Lichess,
        url: "https://explorer.lichess.org/x".to_owned(),
        token: Some(ExplorerToken::new("hidden")),
    };
    let debug = format!("{request:?}");
    assert!(!debug.contains("hidden"));
    assert!(debug.contains("redacted"));
}
