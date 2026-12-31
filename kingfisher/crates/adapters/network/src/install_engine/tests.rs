#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::sync::{Arc, Mutex};

use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::install_engine::{
    ArchiveRequest, ArchiveSink, CatalogueRequest, Checksum, EngineCatalogue, EngineEntry,
    EngineError, EngineHttp, EngineTarget, Verification,
};
use kingfisher_app::run_jobs::Cancel;

use super::EngineClient;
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
        checksum: Some(Checksum::parse(GOOD_HASH).unwrap()),
    }
}

fn catalogue_body() -> String {
    r#"[{"name":"Stockfish","version":"17","os":"linux","bmi2":false,"downloadLink":"https://example.test/archive.tar","path":"stockfish"}]"#.to_owned()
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
        Err(EngineError::Request(RequestError::NotAllowed))
    );
    assert_eq!(
        catalogue
            .download(&entry(), Arc::new(RecordingSink::default()), &Cancel::new())
            .await,
        Err(EngineError::Request(RequestError::NotAllowed))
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
        Err(EngineError::Request(RequestError::NotAllowed))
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
        Err(EngineError::Request(RequestError::NotAllowed))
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
    assert_eq!(entries[0].checksum, None);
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
async fn archive_download_streams_to_sink_and_reports_unverified_hash() {
    let body = b"engine-archive-bytes";
    let server = TestServer::start(move |_, _| Reply::ok(body.to_vec())).await;
    let client = Arc::new(EngineClient::new(
        server.client(NetworkPermission::default()),
    ));
    let catalogue = EngineCatalogue::new(client);
    let sink = Arc::new(RecordingSink::default());
    let mut unverified = entry();
    unverified.checksum = None;
    let receipt = catalogue
        .download(&unverified, sink.clone(), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(receipt.bytes, body.len() as u64);
    assert!(matches!(
        receipt.verification,
        Verification::Unverified { computed } if computed == Checksum::parse(
            "be2fcfb0b1df2a41a2532b2bbd7835b267ad3c90b127c33dc41d85395cf6ef9a"
        ).unwrap()
    ));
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
async fn engine_http_errors_map_through_the_shared_vocabulary() {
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
        EngineError::Request(RequestError::Status(503))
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
        Err(EngineError::Request(RequestError::Status(503)))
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
        Err(EngineError::Request(RequestError::Malformed))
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
        Err(EngineError::Request(RequestError::Cancelled))
    );
    assert_eq!(server.requests().len(), before);
}

#[test]
fn archive_file_sink_writes_chunks_creates_parents_and_reports_failures() {
    use super::ArchiveFileSink;
    let base = std::env::temp_dir().join(format!(
        "kf-network-sink-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0)
    ));
    let file = base.join("nested").join("engine.archive");
    let sink = ArchiveFileSink::create(&file).expect("sink");
    sink.write(b"first").expect("first");
    sink.write(b"-second").expect("second");
    assert_eq!(
        std::fs::read(&file).expect("read"),
        b"first-second".to_vec()
    );
    // A directory in place of a file cannot be created as a sink.
    let dir = base.join("dir");
    std::fs::create_dir_all(&dir).expect("dir");
    assert!(matches!(
        ArchiveFileSink::create(&dir),
        Err(EngineError::Storage)
    ));
    // A write failure is reported as a storage error.
    #[cfg(target_os = "linux")]
    {
        let sink = ArchiveFileSink::create(std::path::Path::new("/dev/full")).expect("full sink");
        assert_eq!(sink.write(b"data"), Err(EngineError::Storage));
    }
    // A parent path that is a file cannot be created as a directory.
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("blocker");
    assert!(matches!(
        ArchiveFileSink::create(&blocker.join("archive")),
        Err(EngineError::Storage)
    ));
    std::fs::remove_dir_all(&base).expect("cleanup");
}
