//! Deadline scheduling for the opponent animation, take-back and save retries.

use std::time::Duration;

use gpui::Context;

use super::SolvePuzzlesView;
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleSnapshot};

/// Time the opponent's first move stays visibly animated in the view.
pub const OPPONENT_ANIMATION_MS: u64 = 220;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScheduledKind {
    FinishOpponent,
    Timer,
}

impl SolvePuzzlesView {
    pub(super) fn schedule_next_timer(&mut self, cx: &mut Context<Self>) {
        self.timer_generation = self.timer_generation.wrapping_add(1);
        let generation = self.timer_generation;
        self._timer = None;
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let now = self.clock_ms;
        let Some((due, kind)) = next_due(&snapshot, now) else {
            return;
        };
        let delay = Duration::from_millis(due.saturating_sub(now).max(1));
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |view, cx| {
                view.fire_if_current(generation, (due, kind), cx);
            }));
        });
        self._timer = Some(task);
    }

    fn fire_if_current(
        &mut self,
        generation: u64,
        due: (u64, ScheduledKind),
        cx: &mut Context<Self>,
    ) {
        if self.timer_generation == generation {
            self.fire_scheduled(due.0, due.1, cx);
        }
    }

    fn fire_scheduled(&mut self, due_ms: u64, kind: ScheduledKind, cx: &mut Context<Self>) {
        self.clock_ms = self.clock_ms.max(due_ms);
        let action = match kind {
            ScheduledKind::FinishOpponent => PuzzleAction::FinishOpponentMove,
            ScheduledKind::Timer => PuzzleAction::Timer,
        };
        self.dispatch(action, cx);
    }
}

fn next_due(snapshot: &PuzzleSnapshot, now: u64) -> Option<(u64, ScheduledKind)> {
    let mut due: Option<(u64, ScheduledKind)> = None;
    let mut consider = |at: u64, kind: ScheduledKind| {
        if due.is_none_or(|(current, _)| at < current) {
            due = Some((at, kind));
        }
    };
    if snapshot.opponent_moving {
        consider(now + OPPONENT_ANIMATION_MS, ScheduledKind::FinishOpponent);
    }
    if snapshot.wrong_move_pending
        && let Some(at) = snapshot.takeback_at_ms
    {
        consider(at, ScheduledKind::Timer);
    }
    if let Some(at) = snapshot.save_deadline_ms {
        consider(at, ScheduledKind::Timer);
    }
    if let Some(at) = snapshot.save_retry_at_ms {
        consider(at, ScheduledKind::Timer);
    }
    due
}
