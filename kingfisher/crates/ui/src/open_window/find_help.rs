//! Leading from the window to its data and to the page of the program.

use gpui::Context;

use super::Workspace;
use crate::find_help::HelpAction;

impl Workspace {
    pub(super) fn on_help_action(&self, action: HelpAction, cx: &Context<Self>) {
        match action {
            HelpAction::ShowData => cx.open_with_system(&self.services.game.data_dir),
            HelpAction::OpenProject => {
                cx.open_url(&self.services.updates.checker.repository().home_page());
            }
        }
    }
}
