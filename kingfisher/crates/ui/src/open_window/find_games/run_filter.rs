//! Debounced filter and list-search timers of the find-games page.

use gpui::Context;

use super::super::Workspace;

impl Workspace {
    pub(super) fn arm_find_debounce(&mut self, cx: &mut Context<Self>) {
        self.databases.find.timer = None;
        let Some(state) = self.find_state() else {
            return;
        };
        let deadline = [
            state.next_filter_deadline(),
            state.next_players_search_deadline(),
            state.next_tournaments_search_deadline(),
        ]
        .into_iter()
        .flatten()
        .min();
        let Some(deadline) = deadline else {
            return;
        };
        let now = cx.background_executor().now();
        let delay = deadline.saturating_duration_since(now);
        let timer = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |workspace, cx| {
                workspace.tick_find_debounces(cx);
            }));
        });
        self.databases.find.timer = Some(timer);
    }

    fn tick_find_debounces(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(mut state) = self.find_state() else {
            return;
        };
        let filter = state.take_due_filter(now);
        let players = state.take_due_players_search(now);
        let tournaments = state.take_due_tournaments_search(now);
        if filter.is_some() || players.is_some() || tournaments.is_some() {
            self.replace_find_state(state, cx);
        }
        if let Some(request) = filter {
            self.start_find_search(request, cx);
        }
        if let Some(request) = players {
            self.start_find_players(request, cx);
        }
        if let Some(request) = tournaments {
            self.start_find_tournaments(request, cx);
        }
        self.arm_find_debounce(cx);
    }
}
