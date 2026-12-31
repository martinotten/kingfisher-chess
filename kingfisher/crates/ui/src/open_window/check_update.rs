//! Asking for a newer release and showing its page.

use std::sync::Arc;
use std::time::Duration;

use gpui::Context;
use kingfisher_app::check_update::{UpdateChannel, UpdateState};
use kingfisher_app::run_jobs::Cancel;

use super::Workspace;
use super::request_online::wait_for;
use crate::check_update::UpdateAction;

impl Workspace {
    pub(super) fn on_update_action(&mut self, action: UpdateAction, cx: &mut Context<Self>) {
        match action {
            UpdateAction::Check => self.check_update(cx),
            UpdateAction::OpenRelease => {
                if let Some(page) = self.update.release_page() {
                    cx.open_url(page);
                }
            }
        }
    }

    fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.update == UpdateState::Checking {
            return;
        }
        self.update = UpdateState::Checking;
        let checker = Arc::clone(&self.services.updates.checker);
        let current = self.services.updates.current;
        let answer = async move {
            let channel = UpdateChannel::Stable;
            checker.check(channel, current, &Cancel::new()).await
        };
        let take = |workspace: &mut Self, answer, cx: &mut Context<Self>| {
            workspace.update = UpdateState::from_answer(answer);
            workspace.sync_settings_page(cx);
        };
        wait_for(Duration::ZERO, answer, take, cx).detach();
    }
}
