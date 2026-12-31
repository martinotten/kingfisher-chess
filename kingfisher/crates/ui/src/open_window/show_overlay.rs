//! The one question that may lie over the whole window until it is answered.

use gpui::{AnyView, App, Context, FocusHandle, Focusable};

use super::Workspace;
use super::choose_games::ChooserState;
use super::insert_game::InsertState;
use super::navigate_tabs::RenameState;
use super::paste_game::PasteState;

/// What lies over the window.
pub(super) enum Overlay {
    /// Several games to choose from.
    Choose(ChooserState),
    /// A text that describes a game.
    Paste(PasteState),
    /// The database a game is saved into.
    Insert(InsertState),
    /// The name of a tab.
    Rename(RenameState),
}

impl Overlay {
    pub(super) fn view(&self) -> AnyView {
        match self {
            Self::Choose(state) => state.view.clone().into(),
            Self::Paste(state) => state.view.clone().into(),
            Self::Insert(state) => state.view.clone().into(),
            Self::Rename(state) => state.view.clone().into(),
        }
    }

    pub(super) fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Choose(state) => state.view.read(cx).focus_handle(cx),
            Self::Paste(state) => state.view.read(cx).focus_handle(cx),
            Self::Insert(state) => state.view.read(cx).focus_handle(cx),
            Self::Rename(state) => state.view.read(cx).focus_handle(cx),
        }
    }
}

impl Workspace {
    pub(super) fn show_overlay(&mut self, overlay: Overlay, cx: &mut Context<Self>) {
        self.overlay = Some(overlay);
        self.focus_active(cx);
        cx.notify();
    }

    /// Takes the question away; whatever waited for its answer may go on.
    pub(super) fn close_overlay(&mut self, cx: &mut Context<Self>) -> Option<Overlay> {
        let overlay = self.overlay.take();
        self.focus_active(cx);
        cx.notify();
        overlay
    }
}
