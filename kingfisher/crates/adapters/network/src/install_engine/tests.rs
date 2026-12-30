#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::install_engine::{
    ArchiveRequest, ArchiveSink, CatalogueRequest, Checksum, EngineCatalogue, EngineEntry,
    EngineError, EngineHttp, EngineTarget,
};
use kingfisher_app::run_jobs::Cancel;

use super::{EngineClient, map_error};
use crate::allow_network::RequestError;
use crate::allow_network::tests::{Reply, TestServer};

const GOOD_HASH: &str = "be2fcfb0b1df2a41a2532b2bbd7835b267ad3c90b127c33dc41d85395cf6ef9a";

#[derive(Default)]
struct RecordingSink {
    writes: Mutex<Vec<Vec<u8>>>,
    fail: bool,
}

impl ArchiveSink for RecordingSink {
    fn write(&self, chunk: &[u8]) -> Result<(), EngineError> {
        if self.fail {
            return Err(EngineError::Storage);
        }
        self.writes.lock().unwrap().push(chunk.to_vec());
        Ok(())
    }
}

fn target() -> EngineTarget {
    EngineTarget::new("linux", false).unwrap()
}

fn entry() -> EngineEntry {
    EngineEntry {
        name: "Stockfish".to_owned(),
        version: "17".to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: "https://example.test/archive.tar".to_owned(),
        path: "stockfish".to_owned(),
        elo: None,
        download_size: None,
        checksum: Checksum::parse(GOOD_HASH).unwrap(),
    }
}

fn catalogue_body() -> String {
    format!(
        r#"[{{"name":"Stockfish","version":"17","os":"linux","bmi2":false,"downloadLink":"https://example.test/archive.tar","path":"stockfish","checksum":"{GOOD_HASH}"}}]"#
    )
}

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_engine_functions() {
    let server = TestServer::start(|_, _| Reply::ok("[]")).await;
    let client = Arc::new(EngineClient::new(
        server.client(NetworkPermission::new(false)),
    ));
    let catalogue = EngineCatalogue::new(client.clone());
    assert_eq!(
        catalogue.list(&target(), &Cancel::new()).await,
        Err(EngineError::NotAllowed)
    );
    assert_eq!(
        catalogue
            .download(&entry(), Arc::new(RecordingSink::default()), &Cancel::new())
            .await,
        Err(EngineError::NotAllowed)
    );
    assert_eq!(
        client
            .fetch_catalogue(
                CatalogueRequest {
                    url: "https://www.encroissant.org/engines?os=linux&bmi2=false".to_owned(),
                },
                Cancel::new(),
            )
            .await,
        Err(EngineError::NotAllowed)
    );
    assert_eq!(
        client
            .download_archive(
                ArchiveRequest {
                    url: "https://example.test/archive.tar".to_owned(),
                },
                Cancel::new(),
                Arc::new(RecordingSink::default()),
            )
            .await,
        Err(EngineError::NotAllowed)
    );
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn catalogue_request_uses_query_endpoint_and_json_accept_header() {
    let server = TestServer::start(|_, _| Reply::ok(catalogue_body())).await;
    let client = EngineClient::new(server.client(NetworkPermission::default()));
    let catalogue = EngineCatalogue::new(Arc::new(client));
    let entries = catalogue.list(&target(), &Cancel::new()).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "Stockfish");
    assert_eq!(entries[0].checksum.to_hex(), GOOD_HASH);
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/engines?os=linux&bmi2=false");
    assert_eq!(requests[0].header("accept"), Some("application/json"));
    assert!(
        requests[0]
            .header("user-agent")
            .unwrap()
            .starts_with("Kingfisher/")
    );
}

#[tokio::test]
async fn archive_download_streams_to_sink_and_reports_sink_failure() {
    let body = b"engine-archive-bytes";
    let server = TestServer::start(move |_, _| Reply::ok(body.to_vec())).await;
    let client = Arc::new(EngineClient::new(
        server.client(NetworkPermission::default()),
    ));
    let catalogue = EngineCatalogue::new(client);
    let sink = Arc::new(RecordingSink::default());
    let receipt = catalogue
        .download(&entry(), sink.clone(), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(receipt.bytes, body.len() as u64);
    assert_eq!(sink.writes.lock().unwrap().concat(), body);
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path, "/archive.tar");
    assert_eq!(
        requests[0].header("accept"),
        Some("application/octet-stream")
    );
    let failing = Arc::new(RecordingSink {
        fail: true,
        ..RecordingSink::default()
    });
    assert_eq!(
        catalogue.download(&entry(), failing, &Cancel::new()).await,
        Err(EngineError::Storage)
    );
}

#[tokio::test]
async fn engine_http_errors_map_to_flow_errors() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/status" | "/status.tar" => Reply::status(503),
        _ => Reply::ok("[]"),
    })
    .await;
    let client = Arc::new(EngineClient::new(
        server.client(NetworkPermission::default()),
    ));
    assert_eq!(
        client
            .fetch_catalogue(
                CatalogueRequest {
                    url: "https://www.encroissant.org/status".to_owned(),
                },
                Cancel::new(),
            )
            .await
            .unwrap_err(),
        EngineError::Status { status: 503 }
    );
    assert_eq!(
        client
            .download_archive(
                ArchiveRequest {
                    url: "https://example.test/status.tar".to_owned(),
                },
                Cancel::new(),
                Arc::new(RecordingSink::default()),
            )
            .await,
        Err(EngineError::Status { status: 503 })
    );
    assert_eq!(
        client
            .fetch_catalogue(
                CatalogueRequest {
                    url: "http://www.encroissant.org/plain".to_owned(),
                },
                Cancel::new(),
            )
            .await,
        Err(EngineError::Malformed)
    );
    let before = server.requests().len();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        client
            .fetch_catalogue(
                CatalogueRequest {
                    url: "https://www.encroissant.org/engines".to_owned(),
                },
                cancel,
            )
            .await,
        Err(EngineError::Cancelled)
    );
    assert_eq!(server.requests().len(), before);
}

#[test]
fn every_request_error_maps_to_an_engine_error() {
    let cases = [
        (RequestError::NotAllowed, EngineError::NotAllowed),
        (RequestError::Offline, EngineError::Offline),
        (RequestError::TimedOut, EngineError::TimedOut),
        (
            RequestError::RateLimited {
                retry_after: Some(Duration::from_secs(9)),
            },
            EngineError::RateLimited {
                retry_after: Some(Duration::from_secs(9)),
            },
        ),
        (
            RequestError::Status(404),
            EngineError::Status { status: 404 },
        ),
        (RequestError::TooLarge, EngineError::TooLarge),
        (RequestError::Cancelled, EngineError::Cancelled),
        (RequestError::Malformed, EngineError::Malformed),
    ];
    for (input, expected) in cases {
        assert_eq!(map_error(&input), expected);
    }
}
