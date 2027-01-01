use gpui::{Context, KeyDownEvent, Window, px};
use kingfisher_app::find_games::GameId;

use super::{FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::apply_theme::Theme;
use crate::navigate_rows::{reveal_row, target_row};

impl FindGamesView {
    pub(super) fn select_game(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(id) = self
            .state
            .as_ref()
            .and_then(|state| state.rows().nth(index))
            .map(|row| row.id)
        else {
            return;
        };
        reveal_row(
            &self.list_state,
            index,
            px(Theme::current(cx).grow(ROW_HEIGHT)),
        );
        self.emit(FindGamesEvent::Select(id), cx);
    }

    pub(super) fn game_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let selected = state.selected();
        let key = event.keystroke.key.as_str();
        let wanted: Option<fn(GameId) -> FindGamesEvent> = match key {
            "enter" => Some(FindGamesEvent::OpenGame),
            "delete" | "backspace" => Some(FindGamesEvent::AskDelete),
            _ => None,
        };
        if let Some(event) = wanted {
            if let Some(id) = state.selected_game() {
                self.emit(event(id), cx);
            }
            return;
        }
        if let Some(target) = target_row(key, selected, state.rows().len()) {
            self.select_game(target, cx);
        }
    }

    pub(super) fn player_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let rows = state.players();
        let selected = self
            .selected_player
            .as_deref()
            .or_else(|| state.selected_player().map(|row| row.name.as_str()));
        let current = selected.and_then(|name| rows.iter().position(|row| row.name == name));
        let key = event.keystroke.key.as_str();
        if key == "enter" {
            if let Some(row) = current.and_then(|index| rows.get(index)) {
                let name = row.name.clone();
                self.emit(FindGamesEvent::SelectPlayer(name.clone()), cx);
                self.emit(FindGamesEvent::FilterByPlayer(name), cx);
            }
            return;
        }
        let Some(target) = target_row(key, current, rows.len()) else {
            return;
        };
        if let Some(row) = rows.get(target) {
            let name = row.name.clone();
            self.selected_player = Some(name.clone());
            reveal_row(
                &self.players_list,
                target,
                px(Theme::current(cx).grow(ROW_HEIGHT)),
            );
            self.emit(FindGamesEvent::SelectPlayer(name), cx);
        }
    }

    pub(super) fn tournament_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let rows = state.tournaments();
        let selected = self
            .selected_tournament
            .as_deref()
            .or_else(|| state.selected_tournament().map(|row| row.name.as_str()));
        let current = selected.and_then(|name| rows.iter().position(|row| row.name == name));
        let key = event.keystroke.key.as_str();
        if key == "enter" {
            if let Some(row) = current.and_then(|index| rows.get(index)) {
                let name = row.name.clone();
                self.emit(FindGamesEvent::SelectTournament(name.clone()), cx);
                self.emit(FindGamesEvent::FilterByTournament(name), cx);
            }
            return;
        }
        let Some(target) = target_row(key, current, rows.len()) else {
            return;
        };
        if let Some(row) = rows.get(target) {
            let name = row.name.clone();
            self.selected_tournament = Some(name.clone());
            reveal_row(
                &self.tournaments_list,
                target,
                px(Theme::current(cx).grow(ROW_HEIGHT)),
            );
            self.emit(FindGamesEvent::SelectTournament(name), cx);
        }
    }
}
