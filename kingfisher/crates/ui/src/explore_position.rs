//! The opening-explorer side panel for the position shown on the board.

#![allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the side panel composes its compact statistics rows in one view"
)]

mod press_keys;
mod refresh_view;
mod render_games;
mod render_moves;
mod render_panel;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::time::Duration;

use gpui::{App, FocusHandle, Task};
use kingfisher_app::explore_position::{ExploreGameId, ExplorePositionState};
use shakmaty::Move;

/// Delay between two visible explorer updates.
pub const UPDATE_DELAY: Duration = Duration::from_millis(80);

/// Closure that reads the explorer state from its owner.
pub(crate) type ExploreReader = Rc<dyn Fn(&App) -> Option<ExplorePositionState>>;

/// Read access from the view to the app flow's explorer state.
pub struct ExploreAccess {
    read: ExploreReader,
}

impl ExploreAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<ExplorePositionState> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    pub(super) fn read(&self, cx: &App) -> Option<ExplorePositionState> {
        (self.read)(cx)
    }
}

/// Events the explorer reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum ExplorePositionEvent {
    /// The user chose a move from the list.
    PlayMove(Move),
    /// The user opened one of the games below.
    OpenGame {
        /// Database game id.
        id: ExploreGameId,
        /// First ply where the explored position appeared.
        matched_ply: Option<u32>,
    },
    /// The user cancelled the running search.
    Cancel,
    /// The user dismissed the error notice.
    DismissError,
}

pub(super) type EventHandler = Rc<dyn Fn(ExplorePositionEvent, &mut App)>;

/// Side panel view for one position.
pub struct ExplorePositionView {
    access: ExploreAccess,
    displayed: Option<ExplorePositionState>,
    pending: Option<ExplorePositionState>,
    cooldown: bool,
    cooldown_task: Option<Task<()>>,
    moves_focus: FocusHandle,
    games_focus: FocusHandle,
    active_move: usize,
    active_game: usize,
    handler: Option<EventHandler>,
}
