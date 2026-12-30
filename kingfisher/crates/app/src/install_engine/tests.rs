#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many catalogue details in one place"
)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::*;

const GOOD_HASH: &str = "be2fcfb0b1df2a41a2532b2bbd7835b267ad3c90b127c33dc41d85395cf6ef9a";
const CHUNK_HASH: &str = "ef98bad0e37b3e9e4dcbb3de6e5a772a85eaa97ef60e93b933eef7fc8251e91c";

struct FakeHttp {
    catalogues: Mutex<VecDeque<Result<Vec<u8>, EngineError>>>,
    catalogue_requests: Mutex<Vec<CatalogueRequest>>,
    downloads: Mutex<VecDeque<Result<Vec<Vec<u8>>, EngineError>>>,
    download_requests: Mutex<Vec<ArchiveRequest>>,
}

impl FakeHttp {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            catalogues: Mutex::new(VecDeque::new()),
            catalogue_requests: Mutex::new(Vec::new()),
            downloads: Mutex::new(VecDeque::new()),
            download_requests: Mutex::new(Vec::new()),
        })
    }
}

impl EngineHttp for FakeHttp {
    fn fetch_catalogue(
        &self,
        request: CatalogueRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, EngineError>> {
        self.catalogue_requests.lock().unwrap().push(request);
        let response = self
            .catalogues
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(b"[]".to_vec()));
        Box::pin(async move { response })
    }

    fn download_archive(
        &self,
        request: ArchiveRequest,
        _cancel: Cancel,
        sink: Arc<dyn ArchiveSink>,
    ) -> BoxFuture<'static, Result<(), EngineError>> {
        self.download_requests.lock().unwrap().push(request);
        let response = self
            .downloads
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()));
        Box::pin(async move {
            for chunk in response? {
                sink.write(&chunk)?;
            }
            Ok(())
        })
    }
}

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

fn target(os: &str, bmi2: bool) -> EngineTarget {
    EngineTarget::new(os, bmi2).unwrap()
}

fn entry(checksum: Checksum, url: &str) -> EngineEntry {
    EngineEntry {
        name: "Stockfish".to_owned(),
        version: "17".to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: Some("https://example.test/image.png".to_owned()),
        download_url: url.to_owned(),
        path: "stockfish".to_owned(),
        elo: Some(3600),
        download_size: Some(123),
        checksum,
    }
}

fn good_entry() -> EngineEntry {
    entry(
        Checksum::parse(GOOD_HASH).unwrap(),
        "https://example.test/stockfish.tar",
    )
}

#[test]
fn checksums_parse_format_and_reject_invalid_input() {
    let checksum = Checksum::parse(GOOD_HASH).unwrap();
    assert_eq!(checksum.to_hex(), GOOD_HASH);
    assert_eq!(checksum.to_string(), GOOD_HASH);
    assert_eq!(
        Checksum::parse(&GOOD_HASH.to_uppercase()).unwrap(),
        checksum
    );
    assert_eq!(Checksum::parse(&GOOD_HASH[..63]), None);
    assert_eq!(Checksum::parse(&format!("{GOOD_HASH}0")), None);
    assert_eq!(Checksum::parse(&"z".repeat(64)), None);
    assert_eq!(Checksum::parse("not hex"), None);
}

#[test]
fn targets_validate_os_names_and_build_catalog_urls() {
    let linux = target("linux", false);
    assert_eq!(linux.os(), "linux");
    assert!(!linux.bmi2());
    assert_eq!(
        linux.catalog_url(),
        "https://www.encroissant.org/engines?os=linux&bmi2=false"
    );
    let mac = target("macos_arm-1", true);
    assert!(mac.bmi2());
    assert_eq!(
        mac.catalog_url(),
        "https://www.encroissant.org/engines?os=macos_arm-1&bmi2=true"
    );
    for bad in ["", "Linux", "lin ux", "lin/ux", &"a".repeat(33)] {
        assert_eq!(
            EngineTarget::new(bad, false),
            Err(EngineError::InvalidTarget),
            "{bad}"
        );
    }
}

#[test]
fn catalogue_parses_aliases_filters_target_and_validates_entries() {
    let raw = format!(
        r#"[
        {{"name":"Stockfish","version":"17","os":"linux","bmi2":false,
          "image":"https://example.test/i.png",
          "downloadLink":"https://example.test/sf.tar","path":"stockfish",
          "elo":3600,"downloadSize":42,"checksum":"{GOOD_HASH}"}},
        {{"name":"Other","os":"macos","bmi2":false,"downloadLink":"https://example.test/x","sha256":"bad"}},
        {{"name":"OtherCpu","os":"linux","bmi2":true,"download_link":"https://example.test/x","sha256":"bad"}}
    ]"#
    );
    let parsed = parse::parse_catalog(raw.as_bytes(), "linux", false).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        parsed[0],
        EngineEntry {
            name: "Stockfish".to_owned(),
            version: "17".to_owned(),
            os: "linux".to_owned(),
            bmi2: false,
            image: Some("https://example.test/i.png".to_owned()),
            download_url: "https://example.test/sf.tar".to_owned(),
            path: "stockfish".to_owned(),
            elo: Some(3600),
            download_size: Some(42),
            checksum: Checksum::parse(GOOD_HASH).unwrap(),
        }
    );
    let alias = format!(
        r#"[{{"name":"Alias","os":"linux","download_link":"https://example.test/a","sha256":"{GOOD_HASH}"}}]"#
    );
    let parsed = parse::parse_catalog(alias.as_bytes(), "linux", false).unwrap();
    assert_eq!(parsed[0].version, "");
    assert_eq!(parsed[0].image, None);
    assert_eq!(parsed[0].elo, None);
    assert_eq!(parsed[0].download_size, None);
    assert_eq!(parsed[0].path, "");
    assert_eq!(parse::parse_catalog(b"[]", "linux", false).unwrap(), vec![]);
}

#[test]
fn catalogue_rejects_missing_fields_bad_links_and_bad_checksums() {
    let cases = [
        (
            r#"[{"name":"","os":"linux","downloadLink":"https://e.test/a"}]"#,
            "name",
        ),
        (r#"[{"name":"A","os":"linux"}]"#, "link"),
        (
            r#"[{"name":"A","os":"linux","downloadLink":"http://e.test/a"}]"#,
            "link",
        ),
        (
            r#"[{"name":"A","os":"linux","downloadLink":"not a url"}]"#,
            "link",
        ),
        (
            r#"[{"name":"A","os":"linux","downloadLink":"https://e.test/a"}]"#,
            "checksum",
        ),
        (
            r#"[{"name":"A","os":"linux","downloadLink":"https://e.test/a","checksum":"bad"}]"#,
            "checksum",
        ),
        ("not json", "expected"),
    ];
    for (body, needle) in cases {
        let error = parse::parse_catalog(body.as_bytes(), "linux", false).unwrap_err();
        assert!(matches!(error, EngineError::InvalidResponse { .. }));
        assert!(error.to_string().contains(needle), "{error}");
    }
    assert!(parse::valid_download_url("https://example.test/a"));
    assert!(!parse::valid_download_url("http://example.test/a"));
    assert!(!parse::valid_download_url("https://"));
}

#[tokio::test]
async fn list_fetches_the_target_catalogue_and_parses_entries() {
    let http = FakeHttp::new();
    let raw = format!(
        r#"[{{"name":"Stockfish","os":"linux","bmi2":true,"downloadLink":"https://example.test/sf","checksum":"{GOOD_HASH}"}}]"#
    );
    http.catalogues
        .lock()
        .unwrap()
        .push_back(Ok(raw.into_bytes()));
    let catalogue = EngineCatalogue::new(http.clone());
    let entries = catalogue
        .list(&target("linux", true), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "Stockfish");
    assert_eq!(
        http.catalogue_requests.lock().unwrap()[0].url,
        "https://www.encroissant.org/engines?os=linux&bmi2=true"
    );

    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        catalogue.list(&target("linux", true), &cancel).await,
        Err(EngineError::Cancelled)
    );
    assert_eq!(http.catalogue_requests.lock().unwrap().len(), 1);

    http.catalogues
        .lock()
        .unwrap()
        .push_back(Err(EngineError::Offline));
    assert_eq!(
        catalogue.list(&target("linux", true), &Cancel::new()).await,
        Err(EngineError::Offline)
    );
    http.catalogues
        .lock()
        .unwrap()
        .push_back(Ok(b"not json".to_vec()));
    assert!(matches!(
        catalogue.list(&target("linux", true), &Cancel::new()).await,
        Err(EngineError::InvalidResponse { .. })
    ));
}

#[tokio::test]
async fn download_streams_hashes_and_verifies_the_checksum() {
    let http = FakeHttp::new();
    let body = b"chunk-onechunk-two";
    http.downloads
        .lock()
        .unwrap()
        .push_back(Ok(vec![b"chunk-one".to_vec(), b"chunk-two".to_vec()]));
    let catalogue = EngineCatalogue::new(http.clone());
    let sink = Arc::new(RecordingSink::default());
    let entry = entry(
        Checksum::parse(CHUNK_HASH).unwrap(),
        "https://example.test/archive.tar.gz",
    );
    let receipt = catalogue
        .download(&entry, sink.clone(), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(receipt.bytes, body.len() as u64);
    assert_eq!(receipt.checksum, entry.checksum);
    assert_eq!(sink.writes.lock().unwrap().concat(), body);
    assert_eq!(
        http.download_requests.lock().unwrap()[0].url,
        "https://example.test/archive.tar.gz"
    );
}

#[tokio::test]
async fn download_rejects_mismatched_checksum_and_bad_urls() {
    let http = FakeHttp::new();
    http.downloads
        .lock()
        .unwrap()
        .push_back(Ok(vec![b"wrong".to_vec()]));
    let catalogue = EngineCatalogue::new(http.clone());
    let sink = Arc::new(RecordingSink::default());
    let error = catalogue
        .download(&good_entry(), sink.clone(), &Cancel::new())
        .await
        .unwrap_err();
    let expected = Checksum::parse(GOOD_HASH).unwrap();
    let actual =
        Checksum::parse("8810ad581e59f2bc3928b261707a71308f7e139eb04820366dc4d5c18d980225")
            .unwrap();
    assert_eq!(error, EngineError::ChecksumMismatch { expected, actual });
    assert!(error.to_string().contains(GOOD_HASH));
    assert!(error.to_string().contains(&actual.to_hex()));
    assert_eq!(sink.writes.lock().unwrap().concat(), b"wrong");

    let http = FakeHttp::new();
    let catalogue = EngineCatalogue::new(http.clone());
    let mut bad = good_entry();
    bad.download_url = "http://example.test/archive".to_owned();
    assert_eq!(
        catalogue
            .download(&bad, Arc::new(RecordingSink::default()), &Cancel::new())
            .await,
        Err(EngineError::InvalidDownloadUrl)
    );
    assert!(http.download_requests.lock().unwrap().is_empty());

    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        catalogue
            .download(&good_entry(), Arc::new(RecordingSink::default()), &cancel)
            .await,
        Err(EngineError::Cancelled)
    );
}

#[tokio::test]
async fn download_propagates_port_and_sink_errors() {
    let http = FakeHttp::new();
    http.downloads
        .lock()
        .unwrap()
        .push_back(Err(EngineError::TimedOut));
    let catalogue = EngineCatalogue::new(http.clone());
    assert_eq!(
        catalogue
            .download(
                &good_entry(),
                Arc::new(RecordingSink::default()),
                &Cancel::new()
            )
            .await,
        Err(EngineError::TimedOut)
    );

    let http = FakeHttp::new();
    http.downloads
        .lock()
        .unwrap()
        .push_back(Ok(vec![b"engine-archive-bytes".to_vec()]));
    let catalogue = EngineCatalogue::new(http);
    let sink = Arc::new(RecordingSink {
        fail: true,
        ..RecordingSink::default()
    });
    assert_eq!(
        catalogue
            .download(&good_entry(), sink, &Cancel::new())
            .await,
        Err(EngineError::Storage)
    );
}

#[test]
fn error_messages_describe_engine_failures() {
    let checksum = Checksum::parse(GOOD_HASH).unwrap();
    let cases = [
        (EngineError::InvalidTarget, "operating system"),
        (EngineError::InvalidDownloadUrl, "URL"),
        (EngineError::NotAllowed, "disabled"),
        (EngineError::Offline, "reached"),
        (EngineError::TimedOut, "timed out"),
        (EngineError::TooLarge, "too large"),
        (
            EngineError::RateLimited { retry_after: None },
            "rate limited",
        ),
        (EngineError::Status { status: 500 }, "500"),
        (EngineError::Cancelled, "cancelled"),
        (EngineError::Malformed, "malformed"),
        (
            EngineError::InvalidResponse {
                message: "bad".to_owned(),
            },
            "bad",
        ),
        (
            EngineError::ChecksumMismatch {
                expected: checksum,
                actual: checksum,
            },
            GOOD_HASH,
        ),
        (EngineError::Storage, "written"),
    ];
    for (error, needle) in cases {
        assert!(error.to_string().contains(needle), "{error}");
    }
}
