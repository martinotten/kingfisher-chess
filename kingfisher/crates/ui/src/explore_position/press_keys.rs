use gpui::{Context, KeyDownEvent, Window};
use kingfisher_app::explore_position::ExplorePositionState;

use super::{ExplorePositionEvent, ExplorePositionView};
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

impl ExplorePositionView {
    pub(super) fn on_panel_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let len = self
            .displayed
            .as_ref()
            .and_then(ExplorePositionState::stats)
            .map_or(0, |stats| stats.moves.len());
        match event.keystroke.key.as_str() {
            "down" => self.set_active_move((self.active_move + 1).min(len.saturating_sub(1)), cx),
            "up" => self.set_active_move(self.active_move.saturating_sub(1), cx),
            "home" => self.set_active_move(0, cx),
            "end" => self.set_active_move(len.saturating_sub(1), cx),
            "enter" => self.play_active(cx),
            _ => {}
        }
    }

    fn set_active_move(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_move = index;
        cx.notify();
    }

    fn play_active(&mut self, cx: &mut Context<Self>) {
        let Some(mv) = self
            .displayed
            .as_ref()
            .and_then(ExplorePositionState::stats)
            .and_then(|stats| stats.moves.get(self.active_move))
            .map(|stats| stats.chess_move)
        else {
            return;
        };
        self.emit(ExplorePositionEvent::PlayMove(mv), cx);
    }

    pub(super) fn on_games_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let len = self
            .displayed
            .as_ref()
            .map_or(0, |state| state.games().len());
        match event.keystroke.key.as_str() {
            "down" => self.set_active_game((self.active_game + 1).min(len.saturating_sub(1)), cx),
            "up" => self.set_active_game(self.active_game.saturating_sub(1), cx),
            "home" => self.set_active_game(0, cx),
            "end" => self.set_active_game(len.saturating_sub(1), cx),
            "enter" => self.open_active_game(cx),
            _ => {}
        }
    }

    fn set_active_game(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_game = index;
        cx.notify();
    }

    fn open_active_game(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self
            .displayed
            .as_ref()
            .and_then(|state| state.games().get(self.active_game))
            .cloned()
        else {
            return;
        };
        self.emit(
            ExplorePositionEvent::OpenGame {
                id: row.id,
                matched_ply: Some(0),
            },
            cx,
        );
    }

    pub(super) fn error_problem(
        language: Language,
        state: &ExplorePositionState,
    ) -> Option<Problem> {
        let error = state.error()?;
        Some(Problem::new(
            tr_args!(
                language,
                "explore.error.message",
                "detail" => error.to_string()
            ),
            tr!(language, "explore.error.action"),
        ))
    }
}
