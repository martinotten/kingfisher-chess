//! The generic contract of a tab that hosts a running activity.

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

    /// What closing the tab needs right now.
    fn closing(&mut self, cx: &mut App) -> Closing;

    /// What closing needs after the user chose to end the activity.
    fn end_closing(&mut self, cx: &mut App) -> Closing;

    /// The unfinished or unsaved game to keep in the session file.
    fn unfinished_game(&self, cx: &App) -> Option<ActivityGame>;

    /// Whether this activity shows an idle setup without a running job.
    fn is_idle(&self, cx: &App) -> bool;

    /// Tells the activity that the installed engines changed.
    fn engines_changed(&mut self, engines: &[EngineListing], cx: &mut App);

    /// Stops every process and resolves when all have exited.
    fn close(self: Box<Self>, cx: &mut App) -> BoxFuture<'static, ()>;
}
