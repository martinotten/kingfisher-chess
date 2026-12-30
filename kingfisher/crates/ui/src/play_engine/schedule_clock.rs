//! Sleeping until the next visible clock digit change instead of polling.

use std::time::Duration;

use gpui::Context;
use kingfisher_app::play_engine::{PlayError, PlayScreen, PlaySessionId, PlaySnapshot};

use super::PlayEngineView;
use super::connect_play::PlayAction;

impl PlayEngineView {
    pub(super) fn reschedule_clock(&mut self, snapshot: &PlaySnapshot, cx: &mut Context<Self>) {
        let PlayScreen::Game(game) = &snapshot.screen else {
            self.clock_task = None;
            return;
        };
        let Some(delay) = game.next_clock_change else {
            self.clock_task = None;
            return;
        };
        let session = snapshot.session;
        let duration = Duration::from_millis(delay.0);
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(duration).await;
            drop(weak.update(cx, |view, cx| view.clock_due(session, cx)));
        });
        self.clock_task = Some(task);
    }

    fn clock_due(&mut self, session: PlaySessionId, cx: &mut Context<Self>) {
        self.clock_task = None;
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        if snapshot.session != session {
            return;
        }
        let PlayScreen::Game(game) = &snapshot.screen else {
            return;
        };
        if game.next_clock_change.is_none() {
            return;
        }
        match self.access.update(cx, &PlayAction::Tick) {
            Ok(Some(next)) => {
                self.action_error = None;
                self.install_snapshot(&next, cx);
            }
            Ok(None) => self.clear_snapshot(cx),
            Err(PlayError::GameOver | PlayError::NotStarted) => self.reload(cx),
            Err(error) => {
                self.action_error = Some(error);
                cx.notify();
            }
        }
    }
}
