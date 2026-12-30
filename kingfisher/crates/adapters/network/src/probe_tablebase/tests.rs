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
use kingfisher_app::probe_tablebase::{Tablebase, TablebaseError, TablebaseHttp, TablebaseRequest};
use kingfisher_app::run_jobs::Cancel;

use super::{TablebaseClient, map_error};
use crate::allow_network::RequestError;
use crate::allow_network::tests::{Reply, TestServer};

const FEN: &str = "8/8/8/8/8/8/4K3/7k w - - 0 1";

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_tablebase_functions() {
    let server = TestServer::start(|_, _| Reply::ok("{}")).await;
    let client = Arc::new(TablebaseClient::new(
        server.client(NetworkPermission::new(false)),
    ));
    let tablebase = Tablebase::new(client.clone());
    let error = tablebase.probe(FEN, &Cancel::new()).await.unwrap_err();
    assert_eq!(error, TablebaseError::NotAllowed);
    let error = client
        .fetch(
            TablebaseRequest {
                url: "https://tablebase.lichess.org/standard?fen=8%2F8".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, TablebaseError::NotAllowed);
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn tablebase_probe_uses_encoded_url_and_accept_header() {
    let body = br#"{"dtz":1,"dtm":2,"category":"win","moves":[]}"#;
    let server = TestServer::start(|_, _| Reply::ok(body.to_vec())).await;
    let client = Arc::new(TablebaseClient::new(
        server.client(NetworkPermission::default()),
    ));
    let tablebase = Tablebase::new(client);
    let data = tablebase.probe(FEN, &Cancel::new()).await.unwrap();
    assert_eq!(data.dtz, 1);
    assert_eq!(data.dtm, 2);
    assert_eq!(
        data.category,
        Some(kingfisher_app::probe_tablebase::TablebaseCategory::Win)
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert!(
        requests[0]
            .path
            .starts_with("/standard?fen=8%2F8%2F8%2F8%2F8%2F8%2F4K3%2F7k+w+-+-+0+1")
    );
    assert_eq!(requests[0].header("accept"), Some("application/json"));
}

#[tokio::test]
async fn tablebase_http_errors_map_to_flow_errors() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/status" => Reply::status(503),
        _ => Reply::status(429),
    })
    .await;
    let client = Arc::new(TablebaseClient::new(
        server.client(NetworkPermission::default()),
    ));
    let error = client
        .fetch(
            TablebaseRequest {
                url: "https://tablebase.lichess.org/status".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, TablebaseError::Status { status: 503 });
    let error = client
        .fetch(
            TablebaseRequest {
                url: "https://tablebase.lichess.org/limited".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, TablebaseError::RateLimited { retry_after: None });
    let error = client
        .fetch(
            TablebaseRequest {
                url: "http://tablebase.lichess.org/plain".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, TablebaseError::Malformed);
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn every_request_error_maps_to_tablebase_error() {
    let cases = [
        (RequestError::NotAllowed, TablebaseError::NotAllowed),
        (RequestError::Offline, TablebaseError::Offline),
        (RequestError::TimedOut, TablebaseError::TimedOut),
        (
            RequestError::RateLimited {
                retry_after: Some(Duration::from_secs(4)),
            },
            TablebaseError::RateLimited {
                retry_after: Some(Duration::from_secs(4)),
            },
        ),
        (
            RequestError::Status(404),
            TablebaseError::Status { status: 404 },
        ),
        (RequestError::TooLarge, TablebaseError::TooLarge),
        (RequestError::Cancelled, TablebaseError::Cancelled),
        (RequestError::Malformed, TablebaseError::Malformed),
    ];
    for (input, expected) in cases {
        assert_eq!(map_error(&input), expected);
    }
}
