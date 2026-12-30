//! Builds the immutable view of the tab analysis for the UI.

use super::super::publish_analysis::{
    AnalysisSnapshot, EngineAnalysis, EngineConfig, EngineStatus, ShownLines,
};
use super::{Decision, EngineState};

impl Decision {
    pub(crate) fn snapshot(&self) -> AnalysisSnapshot {
        let legal = self.has_legal_moves();
        AnalysisSnapshot {
            position: self.shown.position().clone(),
            allowed: self.allowed,
            engines: self
                .engines
                .iter()
                .map(|engine| self.engine_analysis(engine, legal))
                .collect(),
        }
    }

    pub(crate) fn configurations(&self) -> Vec<EngineConfig> {
        self.engines
            .iter()
            .map(|engine| engine.config.clone())
            .collect()
    }

    fn engine_analysis(&self, engine: &EngineState, legal: bool) -> EngineAnalysis {
        let position = self.shown.position().clone();
        let lines = if !legal {
            ShownLines::NoLegalMoves { position }
        } else if !engine.shown_lines.is_empty() {
            ShownLines::Ready {
                position,
                lines: engine.shown_lines.values().cloned().collect(),
            }
        } else if self.waiting(engine) {
            ShownLines::Waiting { position }
        } else {
            ShownLines::Empty { position }
        };
        EngineAnalysis {
            id: engine.config.id.clone(),
            name: engine.config.name.clone(),
            settings: engine.config.settings.clone(),
            enabled: engine.enabled,
            status: engine.status.clone(),
            lines,
        }
    }

    fn waiting(&self, engine: &EngineState) -> bool {
        engine.enabled
            && self.allowed
            && matches!(
                engine.status,
                EngineStatus::Starting | EngineStatus::Running
            )
    }
}
