//! Serving the single next deadline the puzzle flow offers.

use std::time::Duration;

use gpui::Context;
use kingfisher_app::solve_puzzles::PuzzleAction;

use super::SolvePuzzlesView;

/// Animation duration exposed for tests; the flow owns the real deadline.
pub const OPPONENT_ANIMATION_MS: u64 = 220;

impl SolvePuzzlesView {
    pub(super) fn schedule_next_timer(&mut self, cx: &mut Context<Self>) {
        self.timer_generation = self.timer_generation.wrapping_add(1);
        let generation = self.timer_generation;
        self._timer = None;
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let Some(due) = snapshot.next_deadline_ms else {
            return;
        };
        let now = u64::try_from(self.access.now(cx).as_millis()).unwrap_or(u64::MAX);
        let delay = Duration::from_millis(due.saturating_sub(now).max(1));
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |view, cx| view.fire_if_current(generation, cx)));
        });
        self._timer = Some(task);
    }

    fn fire_if_current(&mut self, generation: u64, cx: &mut Context<Self>) {
        if self.timer_generation == generation {
            self.dispatch(PuzzleAction::Timer, cx);
        }
    }
}
