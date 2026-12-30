//! Creates app analyses with the desktop runtime and UCI launcher.

use std::sync::Arc;

use kingfisher_app::analyse_position::{AnalyseError, Analysis, EngineConfig, PositionPath};
use kingfisher_app::run_engine::EngineLauncher;
use kingfisher_ui::open_window::{AnalysisControl, StartAnalysis};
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
