#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many catalogue details in one place"
)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;

use crate::allow_network::RequestError;
use crate::remember_choice::{ChoiceStore, MemoryStore};
use crate::run_engine::{EngineBinary, EngineDescription};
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

fn entry(checksum: Option<Checksum>, url: &str) -> EngineEntry {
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
        Some(Checksum::parse(GOOD_HASH).unwrap()),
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
    assert!(EngineTarget::new(&"a".repeat(32), true).is_ok());
    assert_eq!(
        EngineTarget::new(&"a".repeat(33), false),
        Err(EngineError::InvalidTarget)
    );
    let mac = target("macos_arm-1", true);
    assert!(mac.bmi2());
    assert_eq!(
        mac.catalog_url(),
        "https://www.encroissant.org/engines?os=macos_arm-1&bmi2=true"
    );
    for bad in ["", "Linux", "lin ux", "lin/ux"] {
        assert_eq!(
            EngineTarget::new(bad, false),
            Err(EngineError::InvalidTarget),
            "{bad}"
        );
    }
}

#[test]
fn catalogue_parses_real_entries_without_checksums_and_skips_bad_entries() {
    let raw = format!(
        r#"[
        {{"name":"Stockfish","version":"17","os":"linux","bmi2":false,
          "image":"https://example.test/i.png",
          "downloadLink":"https://example.test/sf.tar","path":"stockfish",
          "elo":3600,"downloadSize":42}},
        {{"name":"WithChecksum","os":"linux","bmi2":false,
          "download_link":"https://example.test/a","sha256":"{GOOD_HASH}"}},
        {{"name":"OtherOs","os":"macos","bmi2":false,"downloadLink":"https://example.test/x"}},
        {{"name":"","os":"linux","bmi2":false,"downloadLink":"https://example.test/x"}},
        {{"name":"BadLink","os":"linux","bmi2":false,"downloadLink":"http://example.test/x"}},
        {{"name":"BadHash","os":"linux","bmi2":false,"downloadLink":"https://example.test/x","checksum":"bad"}},
        {{"name":"NullFields","os":"linux","bmi2":false,"version":null,"image":null,"path":null,"elo":null,"downloadSize":null,"downloadLink":"https://example.test/n","checksum":null}},
        null,
        42
    ]"#
    );
    let parsed = parse_catalog::parse_catalog(raw.as_bytes(), "linux", false).unwrap();
    assert_eq!(parsed.len(), 3);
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
            checksum: None,
        }
    );
    assert_eq!(
        parsed[1].checksum,
        Some(Checksum::parse(GOOD_HASH).unwrap())
    );
    assert_eq!(parsed[1].version, "");
    assert_eq!(parsed[1].image, None);
    assert_eq!(
        parse_catalog::parse_catalog(b"[]", "linux", false).unwrap(),
        vec![]
    );
}

#[test]
fn catalogue_rejects_malformed_documents() {
    for (body, needle) in [(r#"{"name":"x"}"#, "list"), ("not json", "expected")] {
        let error = parse_catalog::parse_catalog(body.as_bytes(), "linux", false).unwrap_err();
        assert!(matches!(error, EngineError::InvalidResponse { .. }));
        assert!(error.to_string().contains(needle), "{error}");
    }
    assert!(parse_catalog::valid_download_url("https://example.test/a"));
    assert!(!parse_catalog::valid_download_url("http://example.test/a"));
    assert!(!parse_catalog::valid_download_url("https://"));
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
        Err(EngineError::Request(RequestError::Cancelled))
    );
    assert_eq!(http.catalogue_requests.lock().unwrap().len(), 1);
    http.catalogues
        .lock()
        .unwrap()
        .push_back(Err(EngineError::Request(RequestError::Offline)));
    assert_eq!(
        catalogue.list(&target("linux", true), &Cancel::new()).await,
        Err(EngineError::Request(RequestError::Offline))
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
async fn download_with_checksum_reports_verified_and_streams_hashes() {
    let http = FakeHttp::new();
    let body = b"chunk-onechunk-two";
    http.downloads
        .lock()
        .unwrap()
        .push_back(Ok(vec![b"chunk-one".to_vec(), b"chunk-two".to_vec()]));
    let catalogue = EngineCatalogue::new(http.clone());
    let sink = Arc::new(RecordingSink::default());
    let entry = entry(
        Some(Checksum::parse(CHUNK_HASH).unwrap()),
        "https://example.test/archive.tar.gz",
    );
    let expected = entry.checksum;
    let receipt = catalogue
        .download(&entry, sink.clone(), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(receipt.bytes, body.len() as u64);
    assert_eq!(
        receipt.verification,
        Verification::Verified {
            checksum: expected.unwrap()
        }
    );
    assert_eq!(sink.writes.lock().unwrap().concat(), body);
    assert_eq!(
        http.download_requests.lock().unwrap()[0].url,
        "https://example.test/archive.tar.gz"
    );
}

#[tokio::test]
async fn download_without_checksum_reports_unverified_computed_hash() {
    let http = FakeHttp::new();
    http.downloads
        .lock()
        .unwrap()
        .push_back(Ok(vec![b"wrong".to_vec()]));
    let catalogue = EngineCatalogue::new(http);
    let sink = Arc::new(RecordingSink::default());
    let entry = entry(None, "https://example.test/archive.tar");
    let receipt = catalogue
        .download(&entry, sink.clone(), &Cancel::new())
        .await
        .unwrap();
    let computed =
        Checksum::parse("8810ad581e59f2bc3928b261707a71308f7e139eb04820366dc4d5c18d980225")
            .unwrap();
    assert_eq!(receipt.bytes, 5);
    assert_eq!(receipt.verification, Verification::Unverified { computed });
    assert_eq!(sink.writes.lock().unwrap().concat(), b"wrong");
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
        Err(EngineError::Request(RequestError::Cancelled))
    );
}

#[tokio::test]
async fn download_propagates_port_and_sink_errors() {
    let http = FakeHttp::new();
    http.downloads
        .lock()
        .unwrap()
        .push_back(Err(EngineError::Request(RequestError::TimedOut)));
    let catalogue = EngineCatalogue::new(http);
    assert_eq!(
        catalogue
            .download(
                &good_entry(),
                Arc::new(RecordingSink::default()),
                &Cancel::new()
            )
            .await,
        Err(EngineError::Request(RequestError::TimedOut))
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
fn current_target_uses_the_compiled_operating_system() {
    let target = EngineTarget::current();
    assert_eq!(target.os(), std::env::consts::OS);
    assert!(!target.bmi2());
}

#[test]
fn error_messages_describe_engine_failures() {
    let checksum = Checksum::parse(GOOD_HASH).unwrap();
    let cases = [
        (EngineError::InvalidTarget, "operating system"),
        (EngineError::InvalidDownloadUrl, "URL"),
        (EngineError::Request(RequestError::NotAllowed), "disabled"),
        (EngineError::Request(RequestError::Offline), "reached"),
        (EngineError::Request(RequestError::TimedOut), "timed out"),
        (EngineError::Request(RequestError::TooLarge), "too large"),
        (
            EngineError::Request(RequestError::RateLimited { retry_after: None }),
            "rate limited",
        ),
        (EngineError::Request(RequestError::Status(500)), "500"),
        (EngineError::Request(RequestError::Cancelled), "cancelled"),
        (EngineError::Request(RequestError::Malformed), "malformed"),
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
        (EngineError::Trash, "trash"),
    ];
    for (error, needle) in cases {
        assert!(error.to_string().contains(needle), "{error}");
    }
}

fn description_with_options() -> crate::run_engine::EngineDescription {
    use crate::run_engine::EngineOption;
    crate::run_engine::EngineDescription {
        name: "  Stockfish 17  ".to_owned(),
        author: "Author".to_owned(),
        options: vec![
            EngineOption::Check {
                name: "UCI_ShowWDL".to_owned(),
                default: false,
            },
            EngineOption::Spin {
                name: "Hash".to_owned(),
                default: 16,
                min: 1,
                max: 1024,
            },
            EngineOption::Spin {
                name: "MultiPV".to_owned(),
                default: 1,
                min: 1,
                max: 10,
            },
            EngineOption::Combo {
                name: "Style".to_owned(),
                default: "Solid".to_owned(),
                choices: vec!["Solid".to_owned(), "Sharp".to_owned()],
            },
            EngineOption::String {
                name: "Book".to_owned(),
                default: "book.bin".to_owned(),
            },
            EngineOption::Button {
                name: "Clear Hash".to_owned(),
            },
        ],
    }
}

#[test]
fn engine_option_defaults_and_validation_cover_every_type() {
    use crate::run_engine::{EngineOption, OptionRejection, OptionValue};
    let check = EngineOption::Check {
        name: "Check".to_owned(),
        default: true,
    };
    assert!(matches!(
        check.default_value(),
        Some(OptionValue::Check { value: true, .. })
    ));
    assert!(
        check
            .check(&OptionValue::Check {
                name: "check".to_owned(),
                value: false,
            })
            .is_ok()
    );
    assert_eq!(
        check.check(&OptionValue::Spin {
            name: "Check".to_owned(),
            value: 1
        }),
        Err(OptionRejection::WrongType)
    );
    assert!(
        check
            .check(&OptionValue::Check {
                name: "Check".to_owned(),
                value: false
            })
            .is_ok()
    );
    assert_eq!(
        check.check(&OptionValue::Check {
            name: "Other".to_owned(),
            value: false
        }),
        Err(OptionRejection::InvalidText)
    );
    let spin = EngineOption::Spin {
        name: "Hash".to_owned(),
        default: 16,
        min: 1,
        max: 64,
    };
    assert!(matches!(
        spin.default_value(),
        Some(OptionValue::Spin { value: 16, .. })
    ));
    assert!(
        spin.check(&OptionValue::Spin {
            name: "Hash".to_owned(),
            value: 64
        })
        .is_ok()
    );
    assert_eq!(
        spin.check(&OptionValue::Spin {
            name: "Hash".to_owned(),
            value: 0
        }),
        Err(OptionRejection::OutOfRange)
    );
    assert_eq!(
        spin.check(&OptionValue::Combo {
            name: "Hash".to_owned(),
            value: "x".to_owned()
        }),
        Err(OptionRejection::WrongType)
    );
    let combo = EngineOption::Combo {
        name: "Style".to_owned(),
        default: "A".to_owned(),
        choices: vec!["A".to_owned(), "B".to_owned()],
    };
    assert!(matches!(
        combo.default_value(),
        Some(OptionValue::Combo { value, .. }) if value == "A"
    ));
    assert!(
        combo
            .check(&OptionValue::Combo {
                name: "Style".to_owned(),
                value: "B".to_owned()
            })
            .is_ok()
    );
    assert_eq!(
        combo.check(&OptionValue::Combo {
            name: "Style".to_owned(),
            value: "C".to_owned()
        }),
        Err(OptionRejection::InvalidChoice)
    );
    let text = EngineOption::String {
        name: "Book".to_owned(),
        default: "book.bin".to_owned(),
    };
    assert!(matches!(
        text.default_value(),
        Some(OptionValue::String { value, .. }) if value == "book.bin"
    ));
    assert!(
        text.check(&OptionValue::String {
            name: "Book".to_owned(),
            value: String::new()
        })
        .is_ok()
    );
    assert_eq!(
        text.check(&OptionValue::String {
            name: "Book".to_owned(),
            value: "bad\nline".to_owned()
        }),
        Err(OptionRejection::InvalidText)
    );
    let button = EngineOption::Button {
        name: "Clear Hash".to_owned(),
    };
    assert_eq!(button.default_value(), None);
    assert!(
        button
            .check(&OptionValue::Button {
                name: "Clear Hash".to_owned()
            })
            .is_ok()
    );
    assert_eq!(
        button.check(&OptionValue::Button {
            name: String::new()
        }),
        Err(OptionRejection::InvalidText)
    );
}

#[test]
fn installed_engines_store_describe_configure_rename_reset_and_validation() {
    use crate::run_engine::{EngineOption, OptionRejection, OptionValue};
    let store = MemoryStore::new();
    let mut installed = InstalledEngines::default();
    let binary = EngineBinary::new("/engines/stockfish");
    let engine = installed
        .add_described(binary.clone(), &description_with_options())
        .expect("describe");
    assert_eq!(engine.name(), "Stockfish 17");
    assert_eq!(engine.options().len(), 6);
    assert!(engine.values().is_empty());
    for option in engine.options() {
        if matches!(option, EngineOption::Button { .. }) {
            assert!(engine.current_value(option).is_none());
        } else {
            assert!(engine.current_value(option).is_some());
        }
        assert!(!engine.is_modified(option));
    }
    assert_eq!(
        installed.add_described(binary, &description_with_options()),
        Err(InstalledEngineError::DuplicatePath)
    );
    assert_eq!(installed.rename(engine.id(), "  Renamed  "), Ok(()));
    assert_eq!(installed.entries()[0].name(), "Renamed");
    assert_eq!(
        installed.rename(engine.id(), "   "),
        Err(InstalledEngineError::MissingName)
    );
    assert_eq!(
        installed.rename(&stable_engine_id(std::path::Path::new("/missing")), "X"),
        Err(InstalledEngineError::UnknownEngine)
    );
    installed
        .set_option(
            engine.id(),
            OptionValue::Spin {
                name: "hash".to_owned(),
                value: 128,
            },
        )
        .expect("set spin");
    installed
        .set_option(
            engine.id(),
            OptionValue::Check {
                name: "UCI_ShowWDL".to_owned(),
                value: true,
            },
        )
        .expect("set check");
    installed
        .set_option(
            engine.id(),
            OptionValue::Combo {
                name: "Style".to_owned(),
                value: "Sharp".to_owned(),
            },
        )
        .expect("set combo");
    installed
        .set_option(
            engine.id(),
            OptionValue::String {
                name: "Book".to_owned(),
                value: "other.bin".to_owned(),
            },
        )
        .expect("set string");
    installed
        .set_option(
            engine.id(),
            OptionValue::Button {
                name: "clear hash".to_owned(),
            },
        )
        .expect("set button");
    let stored = &installed.entries()[0];
    assert_eq!(stored.value("hash").map(|value| value.name()), Some("Hash"));
    assert!(
        stored.is_modified(
            stored
                .options()
                .iter()
                .find(|option| option.name() == "Hash")
                .expect("hash")
        )
    );
    assert!(matches!(
        installed.set_option(
            engine.id(),
            OptionValue::Spin {
                name: "Hash".to_owned(),
                value: 0,
            }
        ),
        Err(InstalledEngineError::InvalidOptionValue {
            reason: OptionRejection::OutOfRange,
            ..
        })
    ));
    assert!(matches!(
        installed.set_option(
            engine.id(),
            OptionValue::Spin {
                name: "Missing".to_owned(),
                value: 1,
            }
        ),
        Err(InstalledEngineError::UnknownOption { .. })
    ));
    assert!(matches!(
        installed.reset_option(engine.id(), "Missing"),
        Err(InstalledEngineError::UnknownOption { .. })
    ));
    installed
        .reset_option(engine.id(), "Hash")
        .expect("reset one");
    assert!(
        !installed.entries()[0].is_modified(
            installed.entries()[0]
                .options()
                .iter()
                .find(|option| option.name() == "Hash")
                .expect("hash")
        )
    );
    installed.save(&store).expect("save");
    let (mut loaded, replaced) = InstalledEngines::load(&store);
    assert!(!replaced);
    assert_eq!(loaded, installed);
    loaded.reset_options(engine.id()).expect("reset all");
    assert!(loaded.entries()[0].values().is_empty());
    assert_eq!(
        loaded.reset_options(&stable_engine_id(std::path::Path::new("/missing"))),
        Err(InstalledEngineError::UnknownEngine)
    );
    let option = EngineOption::Button {
        name: "Clear Hash".to_owned(),
    };
    assert!(!loaded.entries()[0].is_modified(&option));
    let raw = r#"[{"id":"engine-x","name":"X","binary":{"path":"/x","arguments":[]},"options":[{"Spin":{"name":"Hash","default":1,"min":1,"max":8}}],"values":[{"Spin":{"name":"Hash","value":9}}]}]"#;
    store.write(INSTALLED_ENGINES_KEY, raw).expect("seed");
    assert!(InstalledEngines::load(&store).1);
    let legacy = r#"[{"id":"engine-x","name":"X","binary":{"path":"/x","arguments":[]},"options":[],"values":[]}]"#;
    store
        .write(INSTALLED_ENGINES_KEY, legacy)
        .expect("seed legacy");
    let (loaded, replaced) = InstalledEngines::load(&store);
    assert!(!replaced);
    assert_eq!(loaded.entries()[0].managed_folder(), None);
    let duplicate = r#"[{"id":"engine-x","name":"X","binary":{"path":"/x","arguments":[]},"options":[{"Button":{"name":"A"}},{"Button":{"name":"A"}}],"values":[]}]"#;
    store.write(INSTALLED_ENGINES_KEY, duplicate).expect("seed");
    assert!(InstalledEngines::load(&store).1);
}

struct RecordingLauncher {
    description: crate::run_engine::EngineDescription,
    configured: Arc<Mutex<Vec<crate::run_engine::OptionValue>>>,
    closed: Arc<Mutex<usize>>,
}

struct RecordingSession {
    description: crate::run_engine::EngineDescription,
    configured: Arc<Mutex<Vec<crate::run_engine::OptionValue>>>,
    closed: Arc<Mutex<usize>>,
}

impl crate::run_engine::EngineLauncher for RecordingLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        _cancel: Cancel,
    ) -> BoxFuture<
        'static,
        Result<Box<dyn crate::run_engine::EngineSession>, crate::run_engine::EngineError>,
    > {
        let session = RecordingSession {
            description: self.description.clone(),
            configured: Arc::clone(&self.configured),
            closed: Arc::clone(&self.closed),
        };
        Box::pin(async move { Ok(Box::new(session) as Box<dyn crate::run_engine::EngineSession>) })
    }
}

impl crate::run_engine::EngineSession for RecordingSession {
    fn description(&self) -> &crate::run_engine::EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        options: &'a [crate::run_engine::OptionValue],
    ) -> BoxFuture<'a, Result<(), crate::run_engine::EngineError>> {
        self.configured
            .lock()
            .expect("configured")
            .extend_from_slice(options);
        Box::pin(async { Ok(()) })
    }

    fn search<'a>(
        &'a mut self,
        _request: crate::run_engine::SearchRequest,
        _cancel: Cancel,
        _on_line: crate::run_engine::LineSink,
    ) -> BoxFuture<'a, Result<crate::run_engine::SearchEnd, crate::run_engine::EngineError>> {
        Box::pin(async { Err(crate::run_engine::EngineError::NotAnEngine) })
    }

    fn log(&self) -> crate::run_engine::EngineLog {
        crate::run_engine::EngineLog::new(1)
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        *self.closed.lock().expect("closed") += 1;
        Box::pin(async {})
    }
}

#[tokio::test]
async fn describe_engine_and_press_option_use_handshake_description_and_close() {
    let configured = Arc::new(Mutex::new(Vec::new()));
    let closed = Arc::new(Mutex::new(0));
    let launcher = RecordingLauncher {
        description: description_with_options(),
        configured: Arc::clone(&configured),
        closed: Arc::clone(&closed),
    };
    let binary = EngineBinary::new("/engines/stockfish");
    let described = describe_engine(&launcher, &binary, &Cancel::new())
        .await
        .expect("describe");
    assert_eq!(described.name, "Stockfish 17");
    assert_eq!(described.options.len(), 6);
    assert_eq!(*closed.lock().expect("closed"), 1);
    press_option(&launcher, &binary, "Clear Hash", &Cancel::new())
        .await
        .expect("press");
    assert!(matches!(
        configured.lock().expect("configured").as_slice(),
        [crate::run_engine::OptionValue::Button { name }] if name == "Clear Hash"
    ));
    assert_eq!(*closed.lock().expect("closed"), 2);
}

#[test]
fn catalogue_folder_naming_and_installed_matching_share_one_rule() {
    let entry = EngineEntry {
        name: "Stock fish 17".to_owned(),
        version: "17.0-beta/1".to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: "https://example.test/engine".to_owned(),
        path: "engine".to_owned(),
        elo: None,
        download_size: None,
        checksum: None,
    };
    assert_eq!(entry.install_folder_name(), "Stock_fish_17-17.0-beta1");
    assert_eq!(
        EngineEntry {
            version: String::new(),
            ..entry.clone()
        }
        .install_folder_name(),
        "Stock_fish_17"
    );

    let mut installed = InstalledEngines::default();
    assert!(!installed.is_installed(&entry));
    installed
        .add(EngineBinary::new("/engines/renamed"), "Other Name")
        .expect("installed by name");
    assert!(!installed.is_installed(&entry));

    let mut managed = InstalledEngines::default();
    managed
        .add_managed(
            EngineBinary::new("/games/engines/Armageddon-1/engine"),
            &EngineDescription {
                name: "Renamed UCI Name".to_owned(),
                ..EngineDescription::default()
            },
            PathBuf::from("/games/engines/Armageddon-1"),
        )
        .expect("managed engine");
    let catalogue = EngineEntry {
        name: "Armageddon".to_owned(),
        version: "1".to_owned(),
        ..entry.clone()
    };
    assert!(managed.is_installed(&catalogue));
    assert!(!managed.is_installed(&EngineEntry {
        name: "Armageddon".to_owned(),
        version: "2".to_owned(),
        ..entry.clone()
    }));

    let mut suffix = InstalledEngines::default();
    suffix
        .add_managed(
            EngineBinary::new("/games/engines/Stock_fish_17-17.0-beta1-2/engine"),
            &EngineDescription {
                name: "Unrelated UCI Name".to_owned(),
                ..EngineDescription::default()
            },
            PathBuf::from("/games/engines/Stock_fish_17-17.0-beta1-2"),
        )
        .expect("suffixed folder");
    assert!(suffix.is_installed(&entry));
    let mut unrelated = InstalledEngines::default();
    unrelated
        .add_managed(
            EngineBinary::new("/games/engines/Stock_fish_17-17.0-beta1-extra/engine"),
            &EngineDescription {
                name: "Unrelated UCI Name".to_owned(),
                ..EngineDescription::default()
            },
            PathBuf::from("/games/engines/Stock_fish_17-17.0-beta1-extra"),
        )
        .expect("unrelated folder");
    assert!(!unrelated.is_installed(&entry));

    let mut by_name = InstalledEngines::default();
    by_name
        .add(
            EngineBinary::new("/engines/stockfish"),
            "stock fish 17 17.0-beta/1",
        )
        .expect("installed by name");
    assert!(by_name.is_installed(&entry));
}
