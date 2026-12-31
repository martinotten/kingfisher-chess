//! Access closures and actions for one game review.

use std::rc::Rc;

use gpui::App;
use kingfisher_app::review_game::{ReviewError, ReviewSettings, ReviewSnapshot};
use kingfisher_app::run_engine::EngineId;
use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::game_tree::NodeId;

/// One installed engine choice shown in the review start form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewEngineChoice {
    /// Stable identifier of the installed engine.
    pub id: EngineId,
    /// Display name reported by the engine.
    pub name: String,
}

impl ReviewEngineChoice {
    /// Creates an engine choice.
    pub fn new(id: EngineId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
        }
    }
}

/// What the review view shows for one game tab.
#[derive(Clone, Debug)]
pub struct ReviewGameState {
    /// Current flow snapshot, including running state, partial and final report.
    pub snapshot: ReviewSnapshot,
    /// Remembered start form settings.
    pub settings: ReviewSettings,
    /// Installed engines the user can choose.
    pub engines: Vec<ReviewEngineChoice>,
    /// Selected node in the game tree, used to mark the current move.
    pub selected_node: NodeId,
    /// Revision of the game now, compared with the reviewed one.
    pub game_revision: Revision,
    /// Whether the game has moves to review.
    pub has_moves: bool,
}

/// What the review view asks its owner to change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewAction {
    /// Remember changed start form settings.
    UpdateSettings(ReviewSettings),
    /// Start a fresh review of the current game snapshot.
    Start,
    /// Cancel the running review.
    Cancel,
    /// Continue a failed or cancelled review.
    Resume,
    /// Write the finished report into the game.
    ApplyReport,
}

type ReviewReader = Rc<dyn Fn(&App) -> Option<ReviewGameState>>;
type ReviewUpdater =
    Rc<dyn Fn(&mut App, &ReviewAction) -> Result<Option<ReviewGameState>, ReviewError>>;

/// The read and update closures that connect a view to its owner.
pub struct ReviewAccess {
    read: ReviewReader,
    update: ReviewUpdater,
}

impl ReviewAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<ReviewGameState> + 'static,
        update: impl Fn(&mut App, &ReviewAction) -> Result<Option<ReviewGameState>, ReviewError>
        + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current state, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<ReviewGameState> {
        (self.read)(cx)
    }

    /// Applies an action and returns the new state.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: &ReviewAction,
    ) -> Result<Option<ReviewGameState>, ReviewError> {
        (self.update)(cx, action)
    }
}

/// Whether the game has moves and the chosen engine is installed.
pub(super) fn start_ready(state: &ReviewGameState) -> bool {
    state.has_moves && !needs_engine(state)
}

/// Whether the user still has to choose one of the installed engines.
pub(super) fn needs_engine(state: &ReviewGameState) -> bool {
    !state
        .engines
        .iter()
        .any(|choice| Some(&choice.id) == state.settings.engine.as_ref())
}
