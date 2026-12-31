use gpui::{Context, KeyDownEvent, Window};

use super::{FindGamesEvent, FindGamesView, LIST_PAGE_STEP};

impl FindGamesView {
    pub(super) fn move_game_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.rows().len();
        if len == 0 {
            return;
        }
        let current = state.selected().unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, len.saturating_sub(1) as isize) as usize;
        self.select_game(next, cx);
    }

    pub(super) fn set_game_selection(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.rows().len();
        if len == 0 {
            return;
        }
        self.select_game(index.min(len - 1), cx);
    }

    pub(super) fn select_game(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(id) = self
            .state
            .as_ref()
            .and_then(|state| state.rows().nth(index))
            .map(|row| row.id)
        else {
            return;
        };
        self.list_state.scroll_to_reveal_item(index);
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
        let len = state.rows().len();
        let selected = state.selected();
        match event.keystroke.key.as_str() {
            "down" => self.move_game_selection(1, cx),
            "up" => self.move_game_selection(-1, cx),
            "page_down" => self.move_game_selection(LIST_PAGE_STEP as isize, cx),
            "page_up" => self.move_game_selection(-(LIST_PAGE_STEP as isize), cx),
            "home" => self.set_game_selection(0, cx),
            "end" => self.set_game_selection(len.saturating_sub(1), cx),
            "enter" => {
                if let Some(index) = selected
                    && let Some(row) = state.rows().nth(index)
                {
                    let id = row.id;
                    self.emit(FindGamesEvent::OpenGame(id), cx);
                }
            }
            "pagedown" => self.move_game_selection(LIST_PAGE_STEP as isize, cx),
            "pageup" => self.move_game_selection(-(LIST_PAGE_STEP as isize), cx),
            _ => {}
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
        let len = state.players().len();
        if len == 0 {
            return;
        }
        let current = self
            .selected_player
            .as_deref()
            .or_else(|| state.selected_player().map(|row| row.name.as_str()))
            .and_then(|name| state.players().iter().position(|row| row.name == name))
            .unwrap_or(0) as isize;
        if event.keystroke.key.as_str() == "enter" {
            if let Some(row) = state.players().get(current as usize) {
                let name = row.name.clone();
                self.selected_player = Some(name.clone());
                self.emit(FindGamesEvent::SelectPlayer(name.clone()), cx);
                self.emit(FindGamesEvent::FilterByPlayer(name), cx);
            }
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "down" => (current + 1).min(len as isize - 1),
            "up" => (current - 1).max(0),
            "home" => 0,
            "end" => len as isize - 1,
            _ => current,
        } as usize;
        if let Some(row) = state.players().get(next) {
            let name = row.name.clone();
            self.selected_player = Some(name.clone());
            self.players_list.scroll_to_reveal_item(next);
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
        let len = state.tournaments().len();
        if len == 0 {
            return;
        }
        let current = self
            .selected_tournament
            .as_deref()
            .or_else(|| state.selected_tournament().map(|row| row.name.as_str()))
            .and_then(|name| state.tournaments().iter().position(|row| row.name == name))
            .unwrap_or(0) as isize;
        if event.keystroke.key.as_str() == "enter" {
            if let Some(row) = state.tournaments().get(current as usize) {
                let name = row.name.clone();
                self.selected_tournament = Some(name.clone());
                self.emit(FindGamesEvent::SelectTournament(name.clone()), cx);
                self.emit(FindGamesEvent::FilterByTournament(name), cx);
            }
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "down" => (current + 1).min(len as isize - 1),
            "up" => (current - 1).max(0),
            "home" => 0,
            "end" => len as isize - 1,
            _ => current,
        } as usize;
        if let Some(row) = state.tournaments().get(next) {
            let name = row.name.clone();
            self.selected_tournament = Some(name.clone());
            self.tournaments_list.scroll_to_reveal_item(next);
            self.emit(FindGamesEvent::SelectTournament(name), cx);
        }
    }
}
