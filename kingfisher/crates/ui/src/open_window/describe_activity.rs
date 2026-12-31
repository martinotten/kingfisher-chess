//! The generic contract of a tab that hosts a running activity.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{AnyView, App, FocusHandle};
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::restore_session::ActivityGame;
use kingfisher_app::run_engine::EngineBinary;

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

    /// Where keyboard input goes while the tab is shown.
    fn focus_handle(&self, cx: &App) -> FocusHandle;

    /// Reloads the view when the tab becomes visible again.
    fn shown(&mut self, cx: &mut App);

    /// Stops visible work when another tab or page replaces this one.
    fn hidden(&mut self, _cx: &mut App) {}

    /// Reads the activity's state into its view again.
    fn reload(&mut self, _cx: &mut App) {}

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
    fn unfinished_game(&self, cx: &App) -> Option<ActivityGame>;

    /// Whether the left bar comes back to this tab instead of opening another one.
    fn is_reusable(&self, cx: &App) -> bool;

    /// Whether this activity writes results that belong to the file `path`.
    fn uses_file(&self, _path: &Path) -> bool {
        false
    }

    /// Follows a renamed file or folder.
    fn file_renamed(&mut self, _from: &Path, _to: &Path, _cx: &mut App) {}

    /// Tells the activity that the installed engines changed.
    fn engines_changed(&mut self, engines: &[EngineListing], cx: &mut App);

    /// Stops every process and resolves when all have exited.
    fn close(self: Box<Self>, cx: &mut App) -> BoxFuture<'static, ()>;
}
