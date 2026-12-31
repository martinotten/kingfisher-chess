//! Access closures and actions for one tab's live analysis.

use kingfisher_app::run_engine::EngineId;
use std::rc::Rc;

use gpui::App;
use kingfisher_app::analyse_position::{AnalyseError, AnalysisSnapshot};

/// One change the analysis view asks its owner to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnalysisAction {
    /// Turn one engine on or off.
    SetEngineEnabled {
        /// The engine to change.
        engine: EngineId,
        /// Whether it should run.
        enabled: bool,
    },
}

/// Closure that reads the tab's current analysis snapshot.
pub(crate) type AnalysisReader = Rc<dyn Fn(&App) -> Option<AnalysisSnapshot>>;

/// Closure that applies an action and returns the new snapshot or an error.
pub(crate) type AnalysisUpdater =
    Rc<dyn Fn(&mut App, &AnalysisAction) -> Result<Option<AnalysisSnapshot>, AnalyseError>>;

/// The read and update closures that connect the analysis view to its owner.
pub struct AnalysisAccess {
    read: AnalysisReader,
    update: AnalysisUpdater,
}

impl AnalysisAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<AnalysisSnapshot> + 'static,
        update: impl Fn(&mut App, &AnalysisAction) -> Result<Option<AnalysisSnapshot>, AnalyseError>
        + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current snapshot, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<AnalysisSnapshot> {
        (self.read)(cx)
    }

    /// Applies an action to the tab's analysis.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: &AnalysisAction,
    ) -> Result<Option<AnalysisSnapshot>, AnalyseError> {
        (self.update)(cx, action)
    }
}
