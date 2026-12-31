//! The opening-explorer side panel for the position shown on the board.

mod refresh_view;
mod render_panel;
mod translate_errors;

pub(crate) use self::translate_errors::error_problem;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Entity, Task};
use kingfisher_app::explore_position::ExplorePositionState;
use shakmaty::Move;

use crate::list_played_moves::PlayedMovesView;

/// Delay between two visible explorer updates.
pub const UPDATE_DELAY: Duration = Duration::from_millis(80);

/// Closure that reads the explorer state from its owner.
pub(crate) type ExploreReader = Rc<dyn Fn(&App) -> Option<Arc<ExplorePositionState>>>;

/// Read access from the view to the app flow's explorer state.
pub struct ExploreAccess {
    read: ExploreReader,
}

impl ExploreAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<Arc<ExplorePositionState>> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    pub(super) fn read(&self, cx: &App) -> Option<Arc<ExplorePositionState>> {
        (self.read)(cx)
    }
}

/// Events the explorer reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum ExplorePositionEvent {
    /// The user chose a move from the list.
    PlayMove(Move),
    /// The user cancelled the running search.
    Cancel,
    /// The user dismissed the error notice.
    DismissError,
}

pub(super) type EventHandler = Rc<dyn Fn(ExplorePositionEvent, &mut App)>;

/// Side panel view for one position.
pub struct ExplorePositionView {
    access: ExploreAccess,
    displayed: Option<Arc<ExplorePositionState>>,
    pending: Option<Arc<ExplorePositionState>>,
    cooldown: bool,
    cooldown_task: Option<Task<()>>,
    moves: Entity<PlayedMovesView>,
    handler: Option<EventHandler>,
}
