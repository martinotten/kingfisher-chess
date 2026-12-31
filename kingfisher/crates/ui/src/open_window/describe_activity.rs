//! The generic contract of a tab that hosts a running activity.

use std::fmt;
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{AnyView, App, Window};
use kingfisher_app::edit_game::{EditedGame, Orientation};
use kingfisher_app::run_engine::EngineBinary;
use kingfisher_domain::game_tree::GameTree;

/// Why closing an activity tab needs a question first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosingQuestion {
    /// A play game has begun but has not finished.
    RunningGame,
}

/// A session write failed while an activity flushed before quitting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityFlushError {
    detail: String,
}

impl ActivityFlushError {
    /// Creates a flush failure from the flow's message.
    pub fn new(detail: impl Into<String>) -> Self {
        Self {
            detail: detail.into(),
        }
    }
}

impl fmt::Display for ActivityFlushError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl std::error::Error for ActivityFlushError {}

/// What closing an activity tab needs before the tab can close.
pub enum Closing {
    /// The activity is idle and can be stopped and closed.
    Ready,
    /// Ask the user one question before deciding.
    Ask(ClosingQuestion),
    /// The activity has an unsaved game that continues as a normal game tab.
    HandOver(Box<EditedGame>),
}

/// One installed engine offered to activities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineListing {
    /// Display name of the installed engine.
    pub name: String,
    /// Binary and arguments launched for the engine.
    pub binary: EngineBinary,
}

/// One live activity owned by the window for an activity tab.
pub trait TabActivity {
    /// The view drawn for this activity.
    fn view(&self) -> AnyView;

    /// Gives keyboard focus to the activity view.
    fn focus(&self, window: &mut Window, cx: &mut App);

    /// Reloads the view when the tab becomes visible again.
    fn shown(&mut self, cx: &mut App);

    /// Stops visible work when another tab or page replaces this one.
    fn hidden(&mut self, _cx: &mut App) {}

    /// Serves the activity's next deadline while the tab may be hidden.
    fn tick(&mut self, _cx: &mut App) {}

    /// The next time the activity needs a tick, even while hidden.
    fn next_deadline(&self, _cx: &App) -> Option<Duration> {
        None
    }

    /// Starts flushing unsaved activity state before quitting, when any.
    fn begin_flush(
        &mut self,
        _cx: &mut App,
    ) -> Option<BoxFuture<'static, Result<(), ActivityFlushError>>> {
        None
    }

    /// What closing the tab needs right now.
    fn closing(&mut self, cx: &mut App) -> Closing;

    /// What closing needs after the user chose to end the activity.
    fn end_closing(&mut self, cx: &mut App) -> Closing;

    /// The unfinished or unsaved game to keep in the session file.
    fn unfinished_game(&self, cx: &App) -> Option<GameTree>;

    /// Board orientation stored with the game in the session file.
    fn orientation(&self, cx: &App) -> Orientation;

    /// Whether this activity shows an idle setup without a running job.
    fn is_idle(&self, cx: &App) -> bool;

    /// Tells the activity that the installed engines changed.
    fn engines_changed(&mut self, engines: &[EngineListing], cx: &mut App);

    /// Stops every process and resolves when all have exited.
    fn close(self: Box<Self>, cx: &mut App) -> BoxFuture<'static, ()>;
}
