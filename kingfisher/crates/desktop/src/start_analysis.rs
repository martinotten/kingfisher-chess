//! Creates app analyses with the desktop runtime and UCI launcher.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kingfisher_app::analyse_position::{AnalyseError, Analysis, EngineConfig, PositionPath};
use kingfisher_app::install_engine::{
    ArchiveSink, DownloadedEngine, EngineCatalogue, EngineEntry, EngineError as CatalogueError,
    EngineTarget, install_archive, installed_cleanup,
};
use kingfisher_app::run_engine::{EngineBinary, EngineError, EngineLauncher};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_network::install_engine::ArchiveFileSink;
use kingfisher_ui::open_window::{AnalysisControl, DownloadEngines, ProbeEngine, StartAnalysis};
use tokio::runtime::Handle;

/// Starts one analysis per game tab.
pub struct LocalAnalysis {
    runtime: Handle,
    launcher: Arc<dyn EngineLauncher>,
}

impl LocalAnalysis {
    /// Creates the factory.
    pub fn new(runtime: Handle, launcher: Arc<dyn EngineLauncher>) -> Self {
        Self { runtime, launcher }
    }
}

impl StartAnalysis for LocalAnalysis {
    fn start(
        &self,
        position: PositionPath,
        engines: Vec<EngineConfig>,
    ) -> Result<Box<dyn AnalysisControl>, AnalyseError> {
        let analysis = Analysis::new(Arc::clone(&self.launcher), &self.runtime, position, engines)?;
        Ok(Box::new(analysis))
    }
}

/// Probes selected binaries through the app's UCI handshake rule.
pub struct LocalEngineProbe {
    runtime: Handle,
    launcher: Arc<dyn EngineLauncher>,
}

impl LocalEngineProbe {
    /// Creates a probe on the desktop runtime.
    pub fn new(runtime: Handle, launcher: Arc<dyn EngineLauncher>) -> Self {
        Self { runtime, launcher }
    }
}

impl ProbeEngine for LocalEngineProbe {
    fn probe(&self, binary: &EngineBinary, cancel: Cancel) -> Result<String, EngineError> {
        self.runtime
            .block_on(kingfisher_app::install_engine::identify_engine(
                self.launcher.as_ref(),
                binary,
                &cancel,
            ))
    }

    fn describe(
        &self,
        binary: &EngineBinary,
        cancel: Cancel,
    ) -> Result<kingfisher_app::run_engine::EngineDescription, EngineError> {
        self.runtime
            .block_on(kingfisher_app::install_engine::describe_engine(
                self.launcher.as_ref(),
                binary,
                &cancel,
            ))
    }

    fn press_option(
        &self,
        binary: &EngineBinary,
        option: &str,
        cancel: Cancel,
    ) -> Result<(), EngineError> {
        self.runtime
            .block_on(kingfisher_app::install_engine::press_option(
                self.launcher.as_ref(),
                binary,
                option,
                &cancel,
            ))
    }
}

/// Runs catalogue requests on the desktop runtime from worker threads.
pub struct LocalDownloads {
    runtime: Handle,
    catalogue: EngineCatalogue,
    directory: PathBuf,
}

impl LocalDownloads {
    /// Creates a downloads port storing archives below `directory`.
    pub fn new(runtime: Handle, catalogue: EngineCatalogue, directory: PathBuf) -> Self {
        Self {
            runtime,
            catalogue,
            directory,
        }
    }

    fn archive_path(&self, entry: &EngineEntry) -> PathBuf {
        let download_dir = self.directory.join("downloads");
        let name = entry
            .name
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let version = entry
            .version
            .chars()
            .filter(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
            })
            .collect::<String>();
        let file = if version.is_empty() {
            format!("{name}.archive")
        } else {
            format!("{name}-{version}.archive")
        };
        download_dir.join(file)
    }
}

struct ProgressSink {
    inner: Arc<dyn ArchiveSink>,
    progress: Arc<dyn Fn(u64) + Send + Sync>,
    received: AtomicU64,
}

impl ArchiveSink for ProgressSink {
    fn write(&self, chunk: &[u8]) -> Result<(), CatalogueError> {
        self.inner.write(chunk)?;
        let total = self
            .received
            .fetch_add(chunk.len() as u64, Ordering::Relaxed)
            .saturating_add(chunk.len() as u64);
        (self.progress)(total);
        Ok(())
    }
}

impl DownloadEngines for LocalDownloads {
    fn list_catalogue(
        &self,
        target: &EngineTarget,
        cancel: Cancel,
    ) -> Result<Vec<EngineEntry>, CatalogueError> {
        self.runtime.block_on(self.catalogue.list(target, &cancel))
    }

    fn download_engine(
        &self,
        entry: &EngineEntry,
        progress: Arc<dyn Fn(u64) + Send + Sync>,
        cancel: Cancel,
    ) -> Result<DownloadedEngine, CatalogueError> {
        let archive = self.archive_path(entry);
        if let Some(parent) = archive.parent() {
            std::fs::create_dir_all(parent).map_err(|_| CatalogueError::Storage)?;
        }
        let file = ArchiveFileSink::create(&archive)?;
        let sink = Arc::new(ProgressSink {
            inner: Arc::new(file),
            progress,
            received: AtomicU64::new(0),
        });
        let receipt = match self
            .runtime
            .block_on(self.catalogue.download(entry, sink, &cancel))
        {
            Ok(receipt) => receipt,
            Err(error) => {
                let _ = std::fs::remove_file(&archive);
                return Err(error);
            }
        };
        let binary = match install_archive(&archive, entry, &self.directory, cancel) {
            Ok(binary) => binary,
            Err(error) => {
                let _ = std::fs::remove_file(&archive);
                return Err(error);
            }
        };
        let (cleanup, cleanup_dir) = installed_cleanup(entry, &binary, &self.directory);
        Ok(DownloadedEngine::with_cleanup(
            binary,
            receipt.bytes,
            cleanup,
            cleanup_dir,
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::cognitive_complexity,
        clippy::disallowed_methods,
        clippy::too_many_lines,
        reason = "desktop tests script fake engines and seed temporary archive folders"
    )]

    use std::sync::Mutex;

    use futures_util::future::BoxFuture;
    use kingfisher_app::install_engine::{
        ArchiveRequest, CatalogueRequest, Checksum, EngineCatalogue, EngineEntry,
        EngineError as CatalogueError, EngineHttp,
    };
    use kingfisher_app::run_engine::{
        EngineDescription, EngineError, EngineLog, EngineOption, EngineSession, LineSink,
        OptionValue, SearchEnd, SearchRequest,
    };

    use super::*;
    use crate::start_runtime::{start_runtime, stop_runtime};

    struct FakeLauncher {
        description: EngineDescription,
        configured: Arc<Mutex<Vec<OptionValue>>>,
        closed: Arc<Mutex<usize>>,
    }

    struct FakeSession {
        description: EngineDescription,
        configured: Arc<Mutex<Vec<OptionValue>>>,
        closed: Arc<Mutex<usize>>,
    }

    impl EngineLauncher for FakeLauncher {
        fn launch(
            &self,
            _engine: EngineBinary,
            _cancel: Cancel,
        ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
            let session = FakeSession {
                description: self.description.clone(),
                configured: Arc::clone(&self.configured),
                closed: Arc::clone(&self.closed),
            };
            Box::pin(async move { Ok(Box::new(session) as Box<dyn EngineSession>) })
        }
    }

    impl EngineSession for FakeSession {
        fn description(&self) -> &EngineDescription {
            &self.description
        }

        fn configure<'a>(
            &'a mut self,
            options: &'a [OptionValue],
        ) -> BoxFuture<'a, Result<(), EngineError>> {
            self.configured
                .lock()
                .expect("configured")
                .extend_from_slice(options);
            Box::pin(async { Ok(()) })
        }

        fn search<'a>(
            &'a mut self,
            _request: SearchRequest,
            _cancel: Cancel,
            _on_line: LineSink,
        ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
            Box::pin(async { Err(EngineError::NotAnEngine) })
        }

        fn log(&self) -> EngineLog {
            EngineLog::new(1)
        }

        fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
            *self.closed.lock().expect("closed") += 1;
            Box::pin(async {})
        }
    }

    struct FakeHttp;

    impl EngineHttp for FakeHttp {
        fn fetch_catalogue(
            &self,
            _request: CatalogueRequest,
            _cancel: Cancel,
        ) -> BoxFuture<'static, Result<Vec<u8>, CatalogueError>> {
            let body = r#"[{"name":"Stockfish","version":"17","os":"linux","bmi2":false,"downloadLink":"https://example.test/a.tar"}]"#;
            Box::pin(async move { Ok(body.as_bytes().to_vec()) })
        }

        fn download_archive(
            &self,
            _request: ArchiveRequest,
            _cancel: Cancel,
            sink: Arc<dyn ArchiveSink>,
        ) -> BoxFuture<'static, Result<(), CatalogueError>> {
            Box::pin(async move {
                sink.write(b"chunk-one")?;
                sink.write(b"-chunk-two")?;
                Ok(())
            })
        }
    }

    fn entry(name: &str, version: &str) -> EngineEntry {
        EngineEntry {
            name: name.to_owned(),
            version: version.to_owned(),
            os: "linux".to_owned(),
            bmi2: false,
            image: None,
            download_url: "https://example.test/a.tar".to_owned(),
            path: "engine".to_owned(),
            elo: None,
            download_size: Some(19),
            checksum: None,
        }
    }

    #[test]
    fn fake_session_search_and_log_cover_the_stub_surface() {
        let description = EngineDescription {
            name: "Stub".to_owned(),
            author: "Author".to_owned(),
            options: Vec::new(),
        };
        let configured = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(0));
        let mut session = FakeSession {
            description: description.clone(),
            configured: Arc::clone(&configured),
            closed: Arc::clone(&closed),
        };
        assert_eq!(session.description(), &description);
        assert!(session.log().entries().is_empty());
        let request = SearchRequest {
            position: shakmaty::Chess::default(),
            moves: Vec::new(),
            searchmoves: Vec::new(),
            multipv: kingfisher_app::run_engine::MultiPv::default(),
            limit: kingfisher_app::run_engine::SearchLimit::Depth(1),
        };
        let runtime = start_runtime().expect("runtime");
        let result =
            runtime.block_on(session.search(request, Cancel::new(), LineSink::new(|_| {})));
        assert!(matches!(result, Err(EngineError::NotAnEngine)));
        stop_runtime(runtime);
    }

    #[test]
    fn probe_describes_options_and_presses_buttons_through_the_launcher() {
        let runtime = start_runtime().expect("runtime");
        let configured = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(0));
        let description = EngineDescription {
            name: "Stockfish".to_owned(),
            author: "Author".to_owned(),
            options: vec![EngineOption::Button {
                name: "Clear Hash".to_owned(),
            }],
        };
        let launcher = Arc::new(FakeLauncher {
            description: description.clone(),
            configured: Arc::clone(&configured),
            closed: Arc::clone(&closed),
        });
        let probe = LocalEngineProbe::new(runtime.handle().clone(), launcher);
        let binary = EngineBinary::new("/engines/stockfish");
        assert_eq!(
            probe
                .describe(&binary, Cancel::new())
                .expect("describe")
                .options,
            description.options
        );
        probe
            .press_option(&binary, "Clear Hash", Cancel::new())
            .expect("press");
        assert!(matches!(
            configured.lock().expect("configured").as_slice(),
            [OptionValue::Button { name }] if name == "Clear Hash"
        ));
        assert_eq!(*closed.lock().expect("closed"), 2);
        assert_eq!(
            probe.probe(&binary, Cancel::new()).expect("probe"),
            "Stockfish"
        );
        assert_eq!(*closed.lock().expect("closed"), 3);
        stop_runtime(runtime);
    }

    struct FailingSink;

    impl ArchiveSink for FailingSink {
        fn write(&self, _chunk: &[u8]) -> Result<(), CatalogueError> {
            Err(CatalogueError::Storage)
        }
    }

    #[test]
    fn progress_sink_propagates_write_failures_before_reporting_progress() {
        let called = Arc::new(Mutex::new(false));
        let seen = Arc::clone(&called);
        let sink = ProgressSink {
            inner: Arc::new(FailingSink),
            progress: Arc::new(move |_| *seen.lock().expect("progress") = true),
            received: AtomicU64::new(0),
        };
        assert_eq!(sink.write(b"abc"), Err(CatalogueError::Storage));
        assert!(!*called.lock().expect("progress"));
    }

    #[test]
    fn downloads_list_catalogue_install_plain_engines_and_clean_up_failed_archives() {
        let runtime = start_runtime().expect("runtime");
        let dir = tempfile::tempdir().expect("tempdir");
        let catalogue = EngineCatalogue::new(Arc::new(FakeHttp));
        let downloads = LocalDownloads::new(
            runtime.handle().clone(),
            catalogue,
            dir.path().join("engines"),
        );
        let entries = downloads
            .list_catalogue(
                &EngineTarget::new("linux", false).expect("target"),
                Cancel::new(),
            )
            .expect("list");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Stockfish");
        let progress = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&progress);
        let mut plain = entry("Stock fish/1", "17.0");
        plain.download_url = "https://example.test/engine.bin".to_owned();
        plain.path = "vendor/engine".to_owned();
        let downloaded = downloads
            .download_engine(
                &plain,
                Arc::new(move |bytes| seen.lock().expect("progress").push(bytes)),
                Cancel::new(),
            )
            .expect("download");
        assert_eq!(downloaded.bytes, 19);
        assert_eq!(downloaded.binary, dir.path().join("engines/vendor/engine"));
        assert_eq!(
            std::fs::read(&downloaded.binary).expect("binary"),
            b"chunk-one-chunk-two"
        );
        assert_eq!(*progress.lock().expect("progress"), vec![9, 19]);
        assert!(
            !dir.path()
                .join("engines/downloads/Stock_fish_1-17.0.archive")
                .exists()
        );
        let no_version =
            downloads.download_engine(&entry("Bare", ""), Arc::new(|_| {}), Cancel::new());
        assert_eq!(no_version, Err(CatalogueError::UnsafeArchive));
        assert!(!dir.path().join("engines/downloads/Bare.archive").exists());
        // A directory that cannot hold the archive reports a storage error.
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"x").expect("blocker");
        let broken = LocalDownloads::new(
            runtime.handle().clone(),
            EngineCatalogue::new(Arc::new(FakeHttp)),
            blocker,
        );
        assert_eq!(
            broken.download_engine(&entry("A", "1"), Arc::new(|_| {}), Cancel::new()),
            Err(CatalogueError::Storage)
        );
        assert!(Checksum::parse("not").is_none());
        stop_runtime(runtime);
    }
}
