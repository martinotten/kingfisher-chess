use std::sync::Arc;

use gpui::{App, Context, Entity, ListOffset, Window, px};
use kingfisher_app::find_games::FindGamesState;

use super::create_view::build_result_select;
use super::parse_filters::format_date;
use super::{FilterKey, FindGamesEvent, FindGamesView};
use crate::enter_text::TextInputView;
use crate::translate_text::Language;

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
        self.state.as_deref()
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
        let state = Arc::new(state);
        self.sync_filter(&state, cx);
        self.sync_search_fields(&state, cx);
        self.sync_result_select(&state, cx);
        self.sync_lists(&state);
        self.sync_selection(&state);
        self.state = Some(state);
    }

    fn sync_filter(&mut self, state: &FindGamesState, cx: &mut Context<Self>) {
        let key = FilterKey {
            database: state.database().to_path_buf(),
            filter: state.filter().clone(),
            condition: state.request().condition.clone(),
        };
        if self.synced_filter.as_ref() == Some(&key) {
            return;
        }
        let echoed = self.pending_filter_echo.as_ref() == Some(&key);
        self.synced_filter = Some(key);
        self.pending_filter_echo = None;
        if !echoed {
            self.write_filter_inputs(state, cx);
        }
    }

    fn write_filter_inputs(&self, state: &FindGamesState, cx: &mut Context<Self>) {
        let filter = state.filter();
        let first = filter.players.first();
        let player = first.and_then(|item| item.name.clone()).unwrap_or_default();
        let min = first
            .and_then(|item| item.rating)
            .filter(|range| range.min > 0)
            .map(|range| range.min.to_string())
            .unwrap_or_default();
        let max = first
            .and_then(|item| item.rating)
            .filter(|range| range.max < u16::MAX)
            .map(|range| range.max.to_string())
            .unwrap_or_default();
        let date_from = filter.date_from.map(format_date).unwrap_or_default();
        let date_to = filter.date_to.map(format_date).unwrap_or_default();
        set_input_text(&self.player_input, &player, cx);
        set_input_text(&self.min_elo_input, &min, cx);
        set_input_text(&self.max_elo_input, &max, cx);
        set_input_text(&self.date_from_input, &date_from, cx);
        set_input_text(&self.date_to_input, &date_to, cx);
        set_input_text(&self.event_input, filter.event.as_deref().unwrap_or(""), cx);
        set_input_text(&self.text_input, filter.text.as_deref().unwrap_or(""), cx);
        if state.request().condition.is_none() {
            set_input_text(&self.condition_input, "", cx);
        }
    }

    fn sync_search_fields(&mut self, state: &FindGamesState, cx: &mut Context<Self>) {
        let player = state
            .player_request()
            .and_then(|request| request.text.clone());
        let tournament = state
            .tournament_request()
            .and_then(|request| request.text.clone());
        let players_search = self.players_search.clone();
        let mut player_sync = SearchSync {
            synced: self.synced_player_search.take(),
            pending: self.pending_player_echo.take(),
        };
        sync_search_field(&players_search, player, &mut player_sync, cx);
        self.synced_player_search = player_sync.synced;
        self.pending_player_echo = player_sync.pending;
        let tournaments_search = self.tournaments_search.clone();
        let mut tournament_sync = SearchSync {
            synced: self.synced_tournament_search.take(),
            pending: self.pending_tournament_echo.take(),
        };
        sync_search_field(&tournaments_search, tournament, &mut tournament_sync, cx);
        self.synced_tournament_search = tournament_sync.synced;
        self.pending_tournament_echo = tournament_sync.pending;
    }

    fn sync_result_select(&mut self, state: &FindGamesState, cx: &mut Context<Self>) {
        let result = state.filter().result;
        if self.result_choice == result {
            return;
        }
        self.result_choice = result;
        let weak = cx.weak_entity();
        self.result_select = build_result_select(cx, weak, Language::current(cx), result);
    }

    fn sync_lists(&mut self, state: &FindGamesState) {
        let rows = state.rows().len();
        if rows != self.rows_len {
            self.list_state.splice(0..self.rows_len, rows);
            self.rows_len = rows;
        }
        if state.generation() != self.last_generation {
            self.last_generation = state.generation();
            self.list_state.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.0),
            });
        }
        let players = state.players().len();
        if players != self.players_len {
            self.players_list.splice(0..self.players_len, players);
            self.players_len = players;
        }
        let tournaments = state.tournaments().len();
        if tournaments != self.tournaments_len {
            self.tournaments_list
                .splice(0..self.tournaments_len, tournaments);
            self.tournaments_len = tournaments;
        }
    }

    fn sync_selection(&mut self, state: &FindGamesState) {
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
    }
}

struct SearchSync {
    synced: Option<Option<String>>,
    pending: Option<Option<String>>,
}

fn sync_search_field(
    entity: &Entity<TextInputView>,
    value: Option<String>,
    sync: &mut SearchSync,
    cx: &mut Context<FindGamesView>,
) {
    if sync.synced.as_ref() == Some(&value) {
        if sync.pending.as_ref() == Some(&value) {
            sync.pending = None;
        }
        return;
    }
    let echoed = sync.pending.as_ref() == Some(&value);
    sync.pending = None;
    if !echoed {
        set_input_text(entity, value.as_deref().unwrap_or(""), cx);
    }
    sync.synced = Some(value);
}

fn set_input_text(entity: &Entity<TextInputView>, text: &str, cx: &mut Context<FindGamesView>) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}
