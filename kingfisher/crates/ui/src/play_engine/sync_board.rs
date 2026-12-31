//! Synchronizing the interactive board with the game snapshot.

use gpui::{App, Context, FocusHandle, Focusable, Window};
use kingfisher_app::play_engine::{GameSnapshot, GameState, PlayScreen};
use shakmaty::Color;
use shakmaty::uci::UciMove;

use super::PlayEngineView;
use crate::draw_board::{Arrow, BoardDisplay, Circle, Orientation, ShapeColor};
use crate::enter_move::BoardState;

impl PlayEngineView {
    pub(super) fn sync_board(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let PlayScreen::Game(game) = &snapshot.screen else {
            return;
        };
        let state = board_state(game, self.board_side, BoardDisplay::current(cx).coordinates);
        if self.board_state.as_ref() == Some(&state) {
            return;
        }
        self.board
            .update(cx, |board, cx| board.set_state(state.clone(), cx));
        self.board_state = Some(state);
    }

    /// Moves keyboard focus to the board while a game is shown.
    pub fn focus_board(&self, window: &mut Window, cx: &mut App) {
        let shows_game = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| matches!(snapshot.screen, PlayScreen::Game(_)));
        if shows_game {
            self.board.update(cx, |board, cx| board.focus(window, cx));
        }
    }

    pub(super) fn board_focus_handle(&self, cx: &App) -> FocusHandle {
        self.board.read(cx).focus_handle(cx)
    }
}

fn board_state(
    game: &GameSnapshot,
    side: f32,
    coordinates: crate::draw_board::Coordinates,
) -> BoardState {
    let read_only = match &game.state {
        GameState::SettingUp | GameState::Over(_) => true,
        GameState::EngineThinking {
            paused: Some(_), ..
        } => true,
        GameState::WhoseTurn(_) => false,
        GameState::EngineThinking { paused: None, .. } => !game.premove_allowed,
    };
    let orientation = match game.bottom {
        Color::White => Orientation::WhiteBottom,
        Color::Black => Orientation::BlackBottom,
    };
    let (circles, arrows) = match &game.premove {
        Some(UciMove::Normal { from, to, .. }) => (
            vec![
                Circle::new(*from, ShapeColor::Yellow),
                Circle::new(*to, ShapeColor::Yellow),
            ],
            vec![Arrow::new(*from, *to, ShapeColor::Yellow).opacity(0.7)],
        ),
        _ => (Vec::new(), Vec::new()),
    };
    BoardState {
        position: game.position.clone(),
        last_move: game.last_move,
        orientation,
        side,
        coordinates,
        premove_allowed: game.premove_allowed,
        circles,
        arrows,
        read_only,
    }
}
