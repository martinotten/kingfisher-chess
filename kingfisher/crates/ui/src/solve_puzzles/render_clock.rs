//! Independent running-time cell so a once-per-second tick redraws only it.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, IntoElement, Render, Task, Window};
use kingfisher_app::solve_puzzles::PuzzleSnapshot;

use super::PuzzleAccess;
use super::render_stats::{format_elapsed, stat_time_cell};
use crate::apply_theme::Theme;
use crate::translate_text::Language;

pub(super) struct SolveClockView {
    access: PuzzleAccess,
    snapshot: Option<Arc<PuzzleSnapshot>>,
    shown_elapsed_ms: u64,
    generation: u64,
    _timer: Option<Task<()>>,
}

impl SolveClockView {
    pub(super) fn new(access: PuzzleAccess, _cx: &mut Context<Self>) -> Self {
        Self {
            access,
            snapshot: None,
            shown_elapsed_ms: 0,
            generation: 0,
            _timer: None,
        }
    }

    pub(super) fn set_snapshot(
        &mut self,
        snapshot: Option<Arc<PuzzleSnapshot>>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot = snapshot;
        self.shown_elapsed_ms = self
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| elapsed_ms(&self.access, snapshot, cx));
        self.reschedule(cx);
        cx.notify();
    }

    pub(super) fn text(&self, language: Language) -> String {
        format_elapsed(language, self.shown_elapsed_ms)
    }

    fn reschedule(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self._timer = None;
        let Some(delay) = self.next_delay(cx) else {
            return;
        };
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |clock, cx| clock.tick(generation, cx)));
        });
        self._timer = Some(task);
    }

    fn next_delay(&self, cx: &App) -> Option<Duration> {
        let snapshot = self.snapshot.as_ref()?;
        if !snapshot.clock_running {
            return None;
        }
        let elapsed = elapsed_ms(&self.access, snapshot, cx);
        Some(Duration::from_millis(1000 - elapsed % 1000))
    }

    fn tick(&mut self, generation: u64, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        self._timer = None;
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        if !snapshot.clock_running {
            return;
        }
        self.shown_elapsed_ms = elapsed_ms(&self.access, snapshot, cx);
        cx.notify();
        self.reschedule(cx);
    }
}

impl Render for SolveClockView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        stat_time_cell(language, self.text(language), theme)
    }
}

pub(super) fn elapsed_ms(access: &PuzzleAccess, snapshot: &PuzzleSnapshot, cx: &App) -> u64 {
    if !snapshot.clock_running {
        return snapshot.elapsed_ms;
    }
    let elapsed = access.now(cx).as_millis();
    let now = u64::try_from(elapsed).unwrap_or(u64::MAX);
    snapshot
        .elapsed_ms
        .saturating_add(now.saturating_sub(snapshot.now_ms))
}
