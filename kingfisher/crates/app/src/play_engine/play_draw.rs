//! Draw offers, claims and resignation as side-to-move conveniences.

use shakmaty::{Color, Position};

use super::describe_game::{GameState, GameUpdate};
use super::error::PlayError;
use super::play_game::PlayGame;
use super::run_clock::Timestamp;

impl PlayGame {
    /// The pending draw offer, if any.
    pub fn draw_offer(&self) -> Option<Color> {
        self.core.draw_offer
    }

    /// Offers a draw for the side to move.
    ///
    /// # Errors
    ///
    /// Returns a typed error when a draw offer is not allowed or pending.
    pub fn offer_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let side = self.core.position.turn();
        self.offer_draw(side, now)
    }

    /// Accepts the pending draw offer for the other side.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::NoDrawOffer`] when no offer is pending.
    pub fn accept_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let Some(by) = self.core.draw_offer else {
            return Err(PlayError::NoDrawOffer);
        };
        self.accept_draw(!by, now)
    }

    /// Claims a draw for the side to move.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::DrawNotClaimable`] when nothing can be claimed.
    pub fn claim_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let side = self.core.position.turn();
        self.claim_draw(side, now)
    }

    /// Resigns for the side that would resign from the board.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the game is not active.
    pub fn resign_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let Some(side) = self.resign_side() else {
            return Err(if matches!(self.state(), GameState::Over(_)) {
                PlayError::GameOver
            } else {
                PlayError::NotStarted
            });
        };
        self.resign(side, now)
    }
}
