//! Closing, session and orientation queries of a play tab.

use kingfisher_domain::game_tree::GameTree;
use shakmaty::Color;

use super::super::describe_game::GameState;
use super::super::describe_snapshot::PlayScreen;
use super::super::describe_tab_actions::PlayClosing;
use super::super::run_clock::Timestamp;
use super::PlayTab;
use super::Stage;

impl PlayTab {
    /// What closing this tab needs right now.
    pub fn closing(&self) -> PlayClosing {
        let Some(tree) = self.tree_with_moves() else {
            return PlayClosing::Ready;
        };
        match &self.stage {
            Stage::Game { game, .. } if matches!(game.state(), GameState::Over(_)) => {
                PlayClosing::HandOver(Box::new(tree))
            }
            Stage::Game { .. } => PlayClosing::AskRunning,
            Stage::Setup { .. } | Stage::Starting => PlayClosing::Ready,
        }
    }

    /// What closing needs after the user chose to end the running game.
    pub fn end(&self) -> PlayClosing {
        match self.tree_with_moves() {
            Some(tree) => PlayClosing::HandOver(Box::new(tree)),
            None => PlayClosing::Ready,
        }
    }

    /// The game tree to keep in the session file, if a move was played.
    pub fn unfinished_game(&self) -> Option<GameTree> {
        self.tree_with_moves()
    }

    /// Whether this tab is an empty setup form.
    pub fn is_idle(&self) -> bool {
        matches!(self.stage, Stage::Setup { .. })
    }

    /// Which colour is at the bottom of the board.
    pub fn bottom_color(&self) -> Color {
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
