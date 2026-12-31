//! Access closures and events between the setup view and its owner.

use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity};
use kingfisher_app::set_up_position::{AppliedSetup, SetupAction, SetupEffects, SetupSnapshot};

use super::SetupPositionView;
use crate::search_opening::{OpeningSearchLabels, OpeningSearchView};
use crate::translate_text::{Language, tr};

/// What the setup view reports back to the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupEvent {
    /// The validated position is ready to start a game or replace the shown one.
    Apply(AppliedSetup),
    /// The user cancelled without changing anything.
    Cancel,
}

/// The new snapshot and side effects after one action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupUpdate {
    /// Current visible state.
    pub snapshot: SetupSnapshot,
    /// Work the owner must carry out.
    pub effects: SetupEffects,
}

type SetupReader = Rc<dyn Fn(&App) -> Option<SetupSnapshot>>;
type SetupUpdater = Rc<dyn Fn(&mut App, &SetupAction) -> Option<SetupUpdate>>;

/// Read and update closures that connect the view to its tab.
pub struct SetupAccess {
    read: SetupReader,
    update: SetupUpdater,
}

pub(super) fn build_opening(
    cx: &mut Context<SetupPositionView>,
    language: Language,
) -> Entity<OpeningSearchView> {
    let weak = cx.weak_entity();
    cx.new(|cx| {
        let labels = OpeningSearchLabels::new(
            tr!(language, "play.setup.start.opening_placeholder"),
            tr!(language, "play.setup.start.opening_label"),
            "setup",
        );
        OpeningSearchView::new(cx, labels, move |suggestion, app| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            view.update(app, |view, cx| {
                view.dispatch(&SetupAction::UseOpening(suggestion), cx);
            });
        })
    })
}

impl SetupAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<SetupSnapshot> + 'static,
        update: impl Fn(&mut App, &SetupAction) -> Option<SetupUpdate> + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the current snapshot, or `None` when the session is gone.
    pub fn read(&self, cx: &App) -> Option<SetupSnapshot> {
        (self.read)(cx)
    }

    pub(crate) fn update(&self, cx: &mut App, action: &SetupAction) -> Option<SetupUpdate> {
        (self.update)(cx, action)
    }
}
