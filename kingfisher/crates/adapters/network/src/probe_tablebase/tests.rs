#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::sync::Arc;

use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::probe_tablebase::{
    Tablebase, TablebaseCategory, TablebaseError, TablebaseHttp, TablebaseRequest,
};
use kingfisher_app::run_jobs::Cancel;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};

use super::TablebaseClient;
use crate::allow_network::tests::{Reply, TestServer};

const FEN: &str = "8/8/8/8/8/8/4K3/7k w - - 0 1";

fn position() -> Chess {
    Fen::from_ascii(FEN.as_bytes())
        .unwrap()
        .into_position(CastlingMode::Standard)
        .unwrap()
}

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_tablebase_functions() {
    let server = TestServer::start(|_, _| Reply::ok("{}")).await;
    let client = Arc::new(TablebaseClient::new(
        server.client(NetworkPermission::new(false)),
    ));
    let tablebase = Tablebase::new(client.clone());
    let error = tablebase
        .probe(&position(), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(error, TablebaseError::Request(RequestError::NotAllowed));
    let error = client
        .fetch(
            TablebaseRequest {
                url: "https://tablebase.lichess.org/standard?fen=8%2F8".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, TablebaseError::Request(RequestError::NotAllowed));
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn tablebase_probe_uses_encoded_url_and_parses_real_fields() {
    let body = br#"{"dtz":1,"precise_dtz":null,"dtm":2,"dtc":null,"category":"win","moves":[]}"#;
    let server = TestServer::start(|_, _| Reply::ok(body.to_vec())).await;
    let client = Arc::new(TablebaseClient::new(
        server.client(NetworkPermission::default()),
    ));
    let tablebase = Tablebase::new(client);
    let data = tablebase.probe(&position(), &Cancel::new()).await.unwrap();
    assert_eq!(data.dtz, Some(1));
    assert_eq!(data.precise_dtz, None);
    assert_eq!(data.dtm, Some(2));
    assert_eq!(data.category, TablebaseCategory::Win);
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
async fn tablebase_http_errors_map_through_the_shared_vocabulary() {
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
    assert_eq!(error, TablebaseError::Request(RequestError::Status(503)));
    let error = client
        .fetch(
            TablebaseRequest {
                url: "https://tablebase.lichess.org/limited".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        error,
        TablebaseError::Request(RequestError::RateLimited { retry_after: None })
    );
    let error = client
        .fetch(
            TablebaseRequest {
                url: "http://tablebase.lichess.org/plain".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, TablebaseError::Request(RequestError::Malformed));
    assert_eq!(server.requests().len(), 2);
}
