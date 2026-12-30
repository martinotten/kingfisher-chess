//! Access closures for one opening practice tab.

use std::rc::Rc;

use gpui::App;
use kingfisher_app::practice_openings::{PracticeAction, PracticeError, PracticeViewState};

type PracticeReader = Rc<dyn Fn(&App) -> Option<PracticeViewState>>;
type PracticeUpdater =
    Rc<dyn Fn(&mut App, &PracticeAction) -> Result<Option<PracticeViewState>, PracticeError>>;

/// The read and update closures that connect a view to its owner.
pub struct PracticeAccess {
    read: PracticeReader,
    update: PracticeUpdater,
}

impl PracticeAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<PracticeViewState> + 'static,
        update: impl Fn(&mut App, &PracticeAction) -> Result<Option<PracticeViewState>, PracticeError>
        + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current state, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<PracticeViewState> {
        (self.read)(cx)
    }

    /// Applies an action and returns the new state.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        action: &PracticeAction,
    ) -> Result<Option<PracticeViewState>, PracticeError> {
        (self.update)(cx, action)
    }
}
