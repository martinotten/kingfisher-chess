use std::rc::Rc;

use gpui::{App, Context};
use kingfisher_app::explore_position::ExplorePositionState;

use super::{ExploreAccess, ExplorePositionEvent, ExplorePositionView, UPDATE_DELAY};

impl ExplorePositionView {
    /// Creates the view from its tab access.
    pub fn new(access: ExploreAccess, cx: &mut Context<Self>) -> Self {
        let displayed = access.read(cx);
        Self {
            access,
            displayed,
            pending: None,
            cooldown: false,
            cooldown_task: None,
            moves_focus: cx.focus_handle().tab_stop(true),
            games_focus: cx.focus_handle().tab_stop(true),
            active_move: 0,
            active_game: 0,
            handler: None,
        }
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(
        &mut self,
        handler: impl Fn(ExplorePositionEvent, &mut App) + 'static,
    ) {
        self.handler = Some(Rc::new(handler));
    }

    /// Reads the state again and updates at most once per [`UPDATE_DELAY`].
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(next) => self.receive(next, cx),
            None => self.clear(cx),
        }
    }

    /// The state currently drawn by the view.
    pub fn displayed_state(&self) -> Option<&ExplorePositionState> {
        self.displayed.as_ref()
    }

    /// The move row highlighted by keyboard navigation.
    pub fn active_move(&self) -> usize {
        self.active_move
    }

    fn receive(&mut self, next: ExplorePositionState, cx: &mut Context<Self>) {
        if self.displayed.as_ref() == Some(&next) {
            self.pending = None;
            return;
        }
        if self.cooldown {
            self.pending = Some(next);
            return;
        }
        self.show(next, cx);
    }

    fn show(&mut self, next: ExplorePositionState, cx: &mut Context<Self>) {
        self.active_move = self.active_move.min(
            next.stats()
                .map_or(0, |stats| stats.moves.len().saturating_sub(1)),
        );
        self.displayed = Some(next);
        self.start_cooldown(cx);
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        if self.displayed.take().is_some() {
            cx.notify();
        }
    }

    fn start_cooldown(&mut self, cx: &mut Context<Self>) {
        self.cooldown = true;
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(UPDATE_DELAY).await;
            drop(weak.update(cx, |view, cx| view.finish_cooldown(cx)));
        });
        self.cooldown_task = Some(task);
        cx.notify();
    }

    fn finish_cooldown(&mut self, cx: &mut Context<Self>) {
        self.cooldown_task = None;
        self.cooldown = false;
        if let Some(next) = self.pending.take() {
            self.show(next, cx);
        }
    }

    pub(super) fn emit(&self, event: ExplorePositionEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }
}
