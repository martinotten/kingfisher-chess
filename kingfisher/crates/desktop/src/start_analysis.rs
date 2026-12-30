//! Creates app analyses with the desktop runtime and UCI launcher.

use std::sync::Arc;

use kingfisher_app::analyse_position::{AnalyseError, Analysis, EngineConfig, PositionPath};
use kingfisher_app::run_engine::{EngineBinary, EngineError, EngineLauncher};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_ui::open_window::{AnalysisControl, ProbeEngine, StartAnalysis};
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
}
