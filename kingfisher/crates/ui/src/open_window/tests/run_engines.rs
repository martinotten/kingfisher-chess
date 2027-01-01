//! Engines without a process for the window tests.

use super::*;

#[derive(Default)]
pub(super) struct FakeProbe {
    pub(super) results: Mutex<HashMap<PathBuf, Result<String, EngineError>>>,
    pub(super) descriptions: Mutex<HashMap<PathBuf, EngineDescription>>,
    pub(super) calls: Mutex<Vec<PathBuf>>,
    pub(super) buttons: Mutex<Vec<(PathBuf, String)>>,
    pub(super) button_error: Mutex<Option<EngineError>>,
    pub(super) panic_describe: AtomicBool,
}

impl FakeProbe {
    pub(super) fn set(&self, path: &Path, result: Result<&str, EngineError>) {
        lock(&self.results).insert(path.to_path_buf(), result.map(str::to_owned));
    }

    pub(super) fn set_description(&self, path: &Path, description: EngineDescription) {
        lock(&self.descriptions).insert(path.to_path_buf(), description);
    }

    pub(super) fn button_calls(&self) -> Vec<(PathBuf, String)> {
        lock(&self.buttons).clone()
    }

    pub(super) fn set_button_error(&self, error: Option<EngineError>) {
        *lock(&self.button_error) = error;
    }

    pub(super) fn panic_next_describe(&self) {
        self.panic_describe.store(true, Ordering::SeqCst);
    }
}

impl ProbeEngine for FakeProbe {
    fn probe(&self, binary: &EngineBinary, _cancel: Cancel) -> Result<String, EngineError> {
        lock(&self.calls).push(binary.path.clone());
        if let Some(result) = lock(&self.results).get(&binary.path) {
            return result.clone();
        }
        if let Some(description) = lock(&self.descriptions).get(&binary.path) {
            return Ok(description.name.clone());
        }
        let name = binary
            .path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Engine");
        Ok(name.to_owned())
    }

    fn describe(
        &self,
        binary: &EngineBinary,
        cancel: Cancel,
    ) -> Result<EngineDescription, EngineError> {
        if self.panic_describe.swap(false, Ordering::SeqCst) {
            panic!("probe job failed");
        }
        lock(&self.calls).push(binary.path.clone());
        if let Some(description) = lock(&self.descriptions).get(&binary.path) {
            return Ok(description.clone());
        }
        self.probe(binary, cancel).map(|name| EngineDescription {
            name,
            ..EngineDescription::default()
        })
    }

    fn press_option(
        &self,
        binary: &EngineBinary,
        option: &str,
        _cancel: Cancel,
    ) -> Result<(), EngineError> {
        if let Some(error) = lock(&self.button_error).clone() {
            return Err(error);
        }
        lock(&self.buttons).push((binary.path.clone(), option.to_owned()));
        Ok(())
    }
}

pub(super) struct FakeDownloads {
    pub(super) catalogues: Mutex<VecDeque<Result<Vec<EngineEntry>, CatalogueError>>>,
    pub(super) downloads: Mutex<VecDeque<Result<DownloadedEngine, CatalogueError>>>,
    pub(super) catalogue_calls: Mutex<usize>,
    pub(super) download_calls: Mutex<usize>,
    pub(super) discard_calls: Mutex<usize>,
    pub(super) discard_error: Mutex<Option<CatalogueError>>,
    pub(super) trash_calls: Mutex<Vec<PathBuf>>,
    pub(super) trash_error: Mutex<Option<CatalogueError>>,
    pub(super) ignore_cancel: AtomicBool,
    pub(super) last_cancel: Mutex<Option<Cancel>>,
}

impl FakeDownloads {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            catalogues: Mutex::new(VecDeque::new()),
            downloads: Mutex::new(VecDeque::new()),
            catalogue_calls: Mutex::new(0),
            download_calls: Mutex::new(0),
            discard_calls: Mutex::new(0),
            discard_error: Mutex::new(None),
            trash_calls: Mutex::new(Vec::new()),
            trash_error: Mutex::new(None),
            ignore_cancel: AtomicBool::new(false),
            last_cancel: Mutex::new(None),
        })
    }

    pub(super) fn push_catalogue(&self, result: Result<Vec<EngineEntry>, CatalogueError>) {
        lock(&self.catalogues).push_back(result);
    }

    pub(super) fn push_download(&self, result: Result<DownloadedEngine, CatalogueError>) {
        lock(&self.downloads).push_back(result);
    }

    pub(super) fn catalogue_calls(&self) -> usize {
        *lock(&self.catalogue_calls)
    }

    pub(super) fn download_calls(&self) -> usize {
        *lock(&self.download_calls)
    }

    pub(super) fn discard_calls(&self) -> usize {
        *lock(&self.discard_calls)
    }

    pub(super) fn fail_discard(&self, error: CatalogueError) {
        *lock(&self.discard_error) = Some(error);
    }

    pub(super) fn ignore_cancel(&self) {
        self.ignore_cancel.store(true, Ordering::SeqCst);
    }

    pub(super) fn allow_discard(&self) {
        *lock(&self.discard_error) = None;
    }

    pub(super) fn last_cancel_cancelled(&self) -> bool {
        lock(&self.last_cancel)
            .as_ref()
            .is_some_and(|cancel| cancel.is_cancelled())
    }

    pub(super) fn trash_calls(&self) -> Vec<PathBuf> {
        lock(&self.trash_calls).clone()
    }

    pub(super) fn fail_trash(&self, error: CatalogueError) {
        *lock(&self.trash_error) = Some(error);
    }
}

impl DownloadEngines for FakeDownloads {
    fn list_catalogue(
        &self,
        _target: &EngineTarget,
        _cancel: Cancel,
    ) -> Result<Vec<EngineEntry>, CatalogueError> {
        *lock(&self.catalogue_calls) += 1;
        lock(&self.catalogues)
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()))
    }

    fn download_engine(
        &self,
        _entry: &EngineEntry,
        progress: Arc<dyn Fn(u64) + Send + Sync>,
        cancel: Cancel,
    ) -> Result<DownloadedEngine, CatalogueError> {
        *lock(&self.download_calls) += 1;
        *lock(&self.last_cancel) = Some(cancel.clone());
        if cancel.is_cancelled() && !self.ignore_cancel.load(Ordering::SeqCst) {
            return Err(CatalogueError::Request(RequestError::Cancelled));
        }
        progress(2);
        progress(5);
        lock(&self.downloads)
            .pop_front()
            .unwrap_or(Ok(DownloadedEngine::new(
                PathBuf::from("/downloaded/engine"),
                5,
            )))
    }

    fn discard_download(&self, _download: &DownloadedEngine) -> Result<(), CatalogueError> {
        *lock(&self.discard_calls) += 1;
        lock(&self.discard_error).clone().map_or(Ok(()), Err)
    }

    fn trash_engine_folder(&self, folder: &Path) -> Result<(), CatalogueError> {
        lock(&self.trash_calls).push(folder.to_path_buf());
        lock(&self.trash_error).clone().map_or(Ok(()), Err)
    }
}

pub(super) struct FakeControl {
    pub(super) snapshot: Arc<Mutex<AnalysisSnapshot>>,
    pub(super) configs: Vec<EngineConfig>,
    pub(super) drops: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) shutdown: Mutex<Option<futures_channel::oneshot::Receiver<()>>>,
}

impl Drop for FakeControl {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

impl AnalysisControl for FakeControl {
    fn snapshot(&self) -> AnalysisSnapshot {
        lock(&self.snapshot).clone()
    }

    fn configurations(&self) -> Vec<EngineConfig> {
        self.configs.clone()
    }

    fn navigate(&self, position: PositionPath) {
        let mut state = lock(&self.snapshot);
        let shown = position.position().clone();
        state.position = shown.clone();
        for engine in &mut state.engines {
            engine.lines = ShownLines::Empty {
                position: shown.clone(),
            };
        }
    }

    fn set_engine_enabled(&self, engine: &EngineId, enabled: bool) -> Result<(), AnalyseError> {
        let mut state = lock(&self.snapshot);
        if let Some(item) = state.engines.iter_mut().find(|item| &item.id == engine) {
            item.enabled = enabled;
            item.status = if enabled {
                EngineStatus::Finished
            } else {
                EngineStatus::Off
            };
            return Ok(());
        }
        Err(AnalyseError::UnknownEngine(engine.clone()))
    }

    fn engine_log(&self, engine: &EngineId) -> Vec<EngineLogEntry> {
        let snapshot = self.snapshot();
        if !snapshot.engine(engine).is_some_and(|state| state.enabled) {
            return Vec::new();
        }
        let text = format!("info string {}", engine.as_str());
        let direction = EngineLogDirection::Received;
        vec![EngineLogEntry { direction, text }]
    }

    fn changed(&self) -> BoxFuture<'_, ()> {
        Box::pin(async { std::future::pending::<()>().await })
    }

    fn shutdown(&self) -> BoxFuture<'static, ()> {
        let receiver = lock(&self.shutdown).take();
        Box::pin(async move {
            if let Some(receiver) = receiver {
                receiver.await.unwrap_or(());
            }
        })
    }
}

pub(super) struct FakeAnalysis {
    pub(super) starts: Mutex<Vec<(PositionPath, Vec<EngineConfig>)>>,
    pub(super) snapshots: Mutex<Vec<Arc<Mutex<AnalysisSnapshot>>>>,
    pub(super) drops: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) fail: AtomicBool,
    pub(super) shutdown_senders: Mutex<Vec<futures_channel::oneshot::Sender<()>>>,
    pub(super) hold_shutdown: AtomicBool,
}

impl Default for FakeAnalysis {
    fn default() -> Self {
        Self {
            starts: Mutex::new(Vec::new()),
            snapshots: Mutex::new(Vec::new()),
            drops: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            fail: AtomicBool::new(false),
            shutdown_senders: Mutex::new(Vec::new()),
            hold_shutdown: AtomicBool::new(false),
        }
    }
}

impl FakeAnalysis {
    pub(super) fn starts(&self) -> usize {
        lock(&self.starts).len()
    }

    pub(super) fn last_snapshot(&self) -> Option<Arc<Mutex<AnalysisSnapshot>>> {
        lock(&self.snapshots).last().cloned()
    }

    pub(super) fn last_engine_ids(&self) -> Vec<EngineId> {
        lock(&self.starts)
            .last()
            .map(|(_, configs)| configs.iter().map(|config| config.id.clone()).collect())
            .unwrap_or_default()
    }

    pub(super) fn drop_count(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }

    pub(super) fn set_fail(&self, value: bool) {
        self.fail.store(value, Ordering::SeqCst);
    }

    pub(super) fn hold_shutdown(&self) {
        self.hold_shutdown.store(true, Ordering::SeqCst);
    }

    pub(super) fn release_shutdowns(&self) {
        for sender in lock(&self.shutdown_senders).drain(..) {
            sender.send(()).unwrap_or(());
        }
    }
}

impl StartAnalysis for FakeAnalysis {
    fn start(
        &self,
        position: PositionPath,
        engines: Vec<EngineConfig>,
    ) -> Result<Box<dyn AnalysisControl>, AnalyseError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(AnalyseError::DuplicateEngine(EngineId::new("broken")));
        }
        let shown = position.position().clone();
        let analyses: Vec<EngineAnalysis> = engines
            .iter()
            .map(|config| EngineAnalysis {
                id: config.id.clone(),
                name: config.name.clone(),
                settings: config.settings.clone(),
                enabled: false,
                status: EngineStatus::Off,
                lines: ShownLines::Empty {
                    position: shown.clone(),
                },
            })
            .collect();
        let snapshot = Arc::new(Mutex::new(AnalysisSnapshot {
            position: position.position().clone(),
            engines: analyses,
        }));
        lock(&self.starts).push((position, engines.clone()));
        lock(&self.snapshots).push(Arc::clone(&snapshot));
        let (sender, receiver) = futures_channel::oneshot::channel();
        if self.hold_shutdown.load(Ordering::SeqCst) {
            lock(&self.shutdown_senders).push(sender);
        } else {
            sender.send(()).unwrap_or(());
        }
        Ok(Box::new(FakeControl {
            snapshot,
            configs: engines,
            drops: Arc::clone(&self.drops),
            shutdown: Mutex::new(Some(receiver)),
        }))
    }
}
