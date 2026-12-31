//! Closing, session and orientation queries of a play tab.

use kingfisher_domain::game_tree::GameTree;
use shakmaty::Color;

use super::super::describe_game::GameState;
use super::super::describe_snapshot::PlayScreen;
use super::super::describe_tab_actions::PlayClosing;
use super::super::run_clock::Timestamp;
use super::PlayTab;
use super::Stage;
use crate::edit_game::Orientation;
use crate::restore_session::ActivityGame;

impl PlayTab {
    /// What closing this tab needs right now.
    pub fn closing(&self) -> PlayClosing {
        let Stage::Game { game, .. } = &self.stage else {
            return PlayClosing::Ready;
        };
        let tree = game.tree();
        if tree.main_line().count() <= 1 {
            return PlayClosing::Ready;
        }
        if matches!(game.state(), GameState::Over(_)) {
            PlayClosing::HandOver(Box::new(tree))
        } else {
            PlayClosing::AskRunning
        }
    }

    /// What closing needs after the user chose to end the running game.
    pub fn end(&self) -> PlayClosing {
        match self.tree_with_moves() {
            Some(tree) => PlayClosing::HandOver(Box::new(tree)),
            None => PlayClosing::Ready,
        }
    }

    /// The game to keep in the session file, if a move was played.
    pub fn unfinished_game(&self) -> Option<ActivityGame> {
        self.tree_with_moves()
            .map(|tree| ActivityGame::from_tree(tree, self.orientation()))
    }

    /// Whether this tab is an empty setup form.
    pub fn is_idle(&self) -> bool {
        matches!(self.stage, Stage::Setup { .. })
    }

    /// Board orientation the game is shown with.
    pub fn orientation(&self) -> Orientation {
        if self.bottom_color() == Color::Black {
            Orientation::Black
        } else {
            Orientation::White
        }
    }

    fn bottom_color(&self) -> Color {
        let PlayScreen::Game(game) = self.snapshot(Timestamp(0)).screen else {
            return Color::White;
        };
        game.bottom
    }

    fn tree_with_moves(&self) -> Option<GameTree> {
        let Stage::Game { game, .. } = &self.stage else {
            return None;
        };
        let tree = game.tree();
        (tree.main_line().count() > 1).then_some(tree)
    }
}
