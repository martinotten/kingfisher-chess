//! Live analysis of one tab's position with several engines and cached lines.

mod analyse_control;
mod build_eval_view;
mod describe_analysis;
mod error;
mod judge_analysis;
mod run_driver;
mod run_engine_job;
mod store_cache;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use shakmaty::Chess;
use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedSender;

use crate::run_engine::EngineLauncher;

use self::analyse_control::Command;
use self::judge_analysis::Decision;
use self::run_driver::{DriverCommand, Shared, send_command, spawn_driver};

pub use self::build_eval_view::{
    BarEvaluation, EvalArrow, EvalArrowBrush, EvalLine, arrows_for_lines, build_eval_arrows,
    evaluate_bar,
};
pub use self::describe_analysis::{
    AnalysisLimit, AnalysisSnapshot, EngineAnalysis, EngineConfig, EngineId, EngineProgram,
    EngineStatus, LineCount, OptionSetting, SearchSettings, SettingValue, ShownLines,
};
pub use self::error::AnalyseError;

/// The live analysis state one tab owns.
pub struct Analysis {
    shared: Arc<Shared>,
    commands: UnboundedSender<DriverCommand>,
}

impl Analysis {
    /// Creates an analysis for `position` with the chosen engines, all off.
    pub fn new(
        launcher: Arc<dyn EngineLauncher>,
        runtime: &Handle,
        position: Chess,
        engines: Vec<EngineConfig>,
    ) -> Result<Self, AnalyseError> {
        check_duplicates(&engines)?;
        let shared = Arc::new(Shared::new(Decision::new(position, engines)));
        let start = tokio::time::Instant::now();
        let commands = spawn_driver(Arc::clone(&shared), launcher, runtime, start);
        Ok(Self { shared, commands })
    }

    /// Returns the current visible state of the tab's analysis.
    pub fn snapshot(&self) -> AnalysisSnapshot {
        self.shared.lock_decision().snapshot()
    }

    /// Returns the chosen engines and their current settings for storing.
    pub fn configurations(&self) -> Vec<EngineConfig> {
        self.shared.lock_decision().configurations()
    }

    /// Waits until the visible state changed since the last call.
    pub async fn changed(&self) {
        self.shared.changes.changed().await;
    }

    /// Shows a new position and lets running engines follow it.
    pub fn navigate(&self, position: Chess) {
        self.send(Command::Navigate(position));
    }

    /// Turns one engine on or off.
    pub fn set_engine_enabled(&self, id: &EngineId, enabled: bool) -> Result<(), AnalyseError> {
        self.require_engine(id)?;
        self.send(Command::SetEnabled {
            engine: id.clone(),
            enabled,
        });
        Ok(())
    }

    /// Toggles one engine on or off.
    pub fn toggle_engine(&self, id: &EngineId) -> Result<(), AnalyseError> {
        self.require_engine(id)?;
        self.send(Command::Toggle { engine: id.clone() });
        Ok(())
    }

    /// Turns all chosen engines on or off.
    pub fn set_all_enabled(&self, enabled: bool) {
        self.send(Command::SetAllEnabled(enabled));
    }

    /// Turns all on unless all are already on, then all off.
    pub fn toggle_all(&self) {
        self.send(Command::ToggleAll);
    }

    /// Changes one engine's settings and applies them to its running work.
    pub fn set_settings(
        &self,
        id: &EngineId,
        settings: SearchSettings,
    ) -> Result<(), AnalyseError> {
        self.require_engine(id)?;
        self.send(Command::SetSettings {
            engine: id.clone(),
            settings,
        });
        Ok(())
    }

    /// Grants or withdraws permission to run engine processes.
    pub fn set_permission(&self, allowed: bool) {
        self.send(Command::SetPermission(allowed));
    }

    fn require_engine(&self, id: &EngineId) -> Result<(), AnalyseError> {
        let decision = self.shared.lock_decision();
        if decision.engine(id).is_some() {
            Ok(())
        } else {
            Err(AnalyseError::UnknownEngine(id.clone()))
        }
    }

    fn send(&self, command: Command) {
        send_command(&self.commands, command);
    }
}

impl Drop for Analysis {
    fn drop(&mut self) {
        self.shared.mark_closed();
        drop(self.commands.send(DriverCommand::Shutdown));
    }
}

fn check_duplicates(engines: &[EngineConfig]) -> Result<(), AnalyseError> {
    for (index, engine) in engines.iter().enumerate() {
        if engines
            .iter()
            .skip(index + 1)
            .any(|other| other.id == engine.id)
        {
            return Err(AnalyseError::DuplicateEngine(engine.id.clone()));
        }
    }
    Ok(())
}
