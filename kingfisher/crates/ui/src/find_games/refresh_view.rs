use super::parse_filters::format_date;
use super::{FindGamesEvent, FindGamesView};
use crate::enter_text::TextInputView;
use gpui::{App, Context, Entity, ListOffset, Window, px};
use kingfisher_app::find_games::FindGamesState;

impl FindGamesView {
    /// Reads the access again and updates the visible state.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(state) => {
                self.install_state(state, cx);
                cx.notify();
            }
            None => {
                self.state = None;
                cx.notify();
            }
        }
    }

    /// The state currently shown.
    pub fn state(&self) -> Option<&FindGamesState> {
        self.state.as_ref()
    }

    /// Focuses the game list for keyboard navigation.
    pub fn focus_list(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.list_focus, cx);
    }

    /// Focuses the player list.
    pub fn focus_players(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.players_focus, cx);
    }

    /// Focuses the tournament list.
    pub fn focus_tournaments(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.tournaments_focus, cx);
    }

    pub(super) fn emit(&self, event: FindGamesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    pub(super) fn install_state(&mut self, state: FindGamesState, cx: &mut Context<Self>) {
        let row_count = state.rows().len();
        if row_count != self.rows_len {
            self.list_state.splice(0..self.rows_len, row_count);
            self.rows_len = row_count;
        }
        if state.generation() != self.last_generation {
            self.last_generation = state.generation();
            self.list_state.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.0),
            });
        }
        self.sync_inputs(&state, cx);
        if self.players_len != state.players().len() {
            self.players_list
                .splice(0..self.players_len, state.players().len());
            self.players_len = state.players().len();
        }
        if self.tournaments_len != state.tournaments().len() {
            self.tournaments_list
                .splice(0..self.tournaments_len, state.tournaments().len());
            self.tournaments_len = state.tournaments().len();
        }
        if self.selected_player.is_none()
            && let Some(selected) = state.selected_player()
        {
            self.selected_player = state
                .players()
                .iter()
                .position(|row| row.name == selected.name);
        }
        if self.selected_tournament.is_none()
            && let Some(selected) = state.selected_tournament()
        {
            self.selected_tournament = state
                .tournaments()
                .iter()
                .position(|row| row.name == selected.name);
        }
        self.state = Some(state);
    }

    fn sync_inputs(&mut self, state: &FindGamesState, cx: &mut Context<Self>) {
        let filter = state.filter();
        let first = filter.players.first();
        let player = first.and_then(|item| item.name.clone()).unwrap_or_default();
        let min = first
            .and_then(|item| item.rating)
            .map(|range| range.min.to_string())
            .unwrap_or_default();
        let max = first
            .and_then(|item| item.rating)
            .map(|range| range.max.to_string())
            .unwrap_or_default();
        let date_from = filter.date_from.map(format_date).unwrap_or_default();
        let date_to = filter.date_to.map(format_date).unwrap_or_default();
        let event = filter.event.clone().unwrap_or_default();
        let text = filter.text.clone().unwrap_or_default();
        set_input_text(&self.player_input, &player, cx);
        set_input_text(&self.min_elo_input, &min, cx);
        set_input_text(&self.max_elo_input, &max, cx);
        set_input_text(&self.date_from_input, &date_from, cx);
        set_input_text(&self.date_to_input, &date_to, cx);
        set_input_text(&self.event_input, &event, cx);
        set_input_text(&self.text_input, &text, cx);
        if state.request().condition.is_none() {
            set_input_text(&self.condition_input, "", cx);
        }
        let player_search = state
            .player_request()
            .and_then(|request| request.text.clone())
            .unwrap_or_default();
        let tournament_search = state
            .tournament_request()
            .and_then(|request| request.text.clone())
            .unwrap_or_default();
        set_input_text(&self.players_search, &player_search, cx);
        set_input_text(&self.tournaments_search, &tournament_search, cx);
    }
}

fn set_input_text(entity: &Entity<TextInputView>, text: &str, cx: &mut Context<FindGamesView>) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}
