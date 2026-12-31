//! Live analysis of one tab's position with several engines and cached lines.

mod apply_options;
mod build_arrows;
mod error;
mod evaluate_bar;
mod judge_searches;
mod publish_analysis;
mod record_logs;
mod run_driver;
mod run_engine_job;
mod send_commands;
mod store_actors;
mod store_results;
#[cfg(test)]
mod tests;

use crate::run_engine::{EngineId, EngineLogEntry};
use futures_util::future::BoxFuture;
use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedSender;

use crate::run_engine::EngineLauncher;

use self::judge_searches::Decision;
use self::run_driver::{DriverCommand, send_command, spawn_driver};
use self::send_commands::Command;
use self::store_actors::Shared;

pub use self::build_arrows::{EvalArrow, EvalLine, arrows_for_lines, build_eval_arrows};
pub use self::error::AnalyseError;
pub use self::evaluate_bar::{BarEvaluation, evaluate_bar};
pub use self::publish_analysis::{
    AnalysisSnapshot, EngineAnalysis, EngineConfig, EngineStatus, PositionPath, SearchSettings,
    ShownLines,
};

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
        position: PositionPath,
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

    /// Shows the position reached by the path and lets running engines follow.
    pub fn navigate(&self, position: PositionPath) {
        self.send(Command::Navigate(Box::new(position)));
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

    /// The last lines exchanged with an engine, also when it failed since.
    pub fn engine_log(&self, id: &EngineId) -> Vec<EngineLogEntry> {
        self.shared.logs.entries(id)
    }

    /// Stops every engine process and resolves when all have exited.
    pub fn shutdown(&self) -> BoxFuture<'static, ()> {
        self.shared.mark_closed();
        let shared = Arc::clone(&self.shared);
        Box::pin(wait_for_actors(shared))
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

async fn wait_for_actors(shared: Arc<Shared>) {
    let mut finished = shared.subscribe_actors();
    while *finished.borrow_and_update() != 0 {
        if finished.changed().await.is_err() {
            break;
        }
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
