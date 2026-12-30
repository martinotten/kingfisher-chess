//! Sleeping until the next visible clock digit change instead of polling.

use std::time::Duration;

use gpui::Context;
use kingfisher_app::play_engine::{GameSnapshot, Millis, PlayError, PlayScreen, PlaySessionId};

use super::PlayEngineView;
use super::connect_play::PlayAction;

impl PlayEngineView {
    pub(super) fn reschedule_clock(
        &mut self,
        session: PlaySessionId,
        game: &GameSnapshot,
        cx: &mut Context<Self>,
    ) {
        self.reschedule_clock_delay(session, game.next_clock_change, cx);
    }

    pub(super) fn reschedule_clock_delay(
        &mut self,
        session: PlaySessionId,
        delay: Option<Millis>,
        cx: &mut Context<Self>,
    ) {
        let Some(delay) = delay else {
            self.clock_task = None;
            return;
        };
        let duration = Duration::from_millis(delay.0);
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(duration).await;
            drop(weak.update(cx, |view, cx| view.clock_due(session, cx)));
        });
        self.clock_task = Some(task);
    }

    pub(super) fn clock_due(&mut self, session: PlaySessionId, cx: &mut Context<Self>) {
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
        let previous_state = game.state.clone();
        let previous_resign = game.resign_side;
        match self.access.update(cx, &PlayAction::Tick) {
            Ok(Some(next)) => {
                self.action_error = None;
                let same_game = next.session == session
                    && matches!(
                        &next.screen,
                        PlayScreen::Game(game)
                            if game.state == previous_state
                                && game.resign_side == previous_resign
                    );
                if same_game {
                    self.clock_tick_snapshot(next, cx);
                } else {
                    self.install_snapshot(&next, cx);
                }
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
