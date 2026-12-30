//! End conditions, draws, resignation, abort and engine-failure decisions.

use kingfisher_domain::run_clock::Timestamp;
use std::collections::HashMap;

use shakmaty::{Chess, Color, Position};

use super::describe_game::{
    DrawReason, EngineFailure, EngineFailureChoice, GameEvent, GameResult, GameState, WinReason,
};
use super::error::PlayError;
use super::run_game::{CoreResult, GameCore};

/// Canonical key of a position for repetition detection.
pub(super) fn key_of(position: &Chess) -> String {
    let fen =
        shakmaty::fen::Fen::from_position(position, shakmaty::EnPassantMode::Legal).to_string();
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

pub(super) fn current_count(position: &Chess, counts: &HashMap<String, u32>) -> u32 {
    counts.get(&key_of(position)).copied().unwrap_or(0)
}

pub(super) fn win_for(side: Color, reason: WinReason) -> GameResult {
    match side {
        Color::White => GameResult::WhiteWins(reason),
        Color::Black => GameResult::BlackWins(reason),
    }
}

impl GameCore {
    pub(super) fn end_on_timeout(&mut self, out: &mut CoreResult) -> Result<(), PlayError> {
        let loser = self.position.turn();
        let winner = !loser;
        let result = if self.position.has_insufficient_material(winner) {
            GameResult::Draw(DrawReason::TimeoutCannotMate)
        } else {
            win_for(winner, WinReason::Timeout)
        };
        self.finish_game(result, out)
    }

    pub(super) fn check_automatic_end(&mut self, out: &mut CoreResult) -> Result<bool, PlayError> {
        let Some(result) = self.automatic_result() else {
            return Ok(false);
        };
        self.finish_game(result, out)?;
        Ok(true)
    }

    fn automatic_result(&self) -> Option<GameResult> {
        if self.position.is_checkmate() {
            return Some(win_for(!self.position.turn(), WinReason::Checkmate));
        }
        if self.position.is_stalemate() {
            return Some(GameResult::Draw(DrawReason::Stalemate));
        }
        if self.position.is_insufficient_material() {
            return Some(GameResult::Draw(DrawReason::InsufficientMaterial));
        }
        if current_count(&self.position, &self.counts) >= 5 {
            return Some(GameResult::Draw(DrawReason::FivefoldRepetition));
        }
        if self.position.halfmoves() >= 150 {
            return Some(GameResult::Draw(DrawReason::SeventyFiveMoveRule));
        }
        None
    }

    pub(super) fn resign(&mut self, side: Color) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        let mut out = CoreResult::new();
        self.finish_game(win_for(!side, WinReason::Resignation), &mut out)?;
        Ok(out)
    }

    pub(super) fn abort(&mut self) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        let mut out = CoreResult::new();
        self.finish_game(GameResult::Aborted, &mut out)?;
        Ok(out)
    }

    pub(super) fn offer_draw(&mut self, side: Color) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        if self.draw_offer.is_some() {
            return Err(PlayError::DrawOfferPending);
        }
        self.draw_offer = Some(side);
        let mut out = CoreResult::new();
        out.events.push(GameEvent::DrawOffered { by: side });
        Ok(out)
    }

    pub(super) fn accept_draw(&mut self, side: Color) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        match self.draw_offer {
            None => Err(PlayError::NoDrawOffer),
            Some(by) if by == side => Err(PlayError::CannotAcceptOwnDrawOffer),
            Some(_) => {
                let mut out = CoreResult::new();
                self.finish_game(GameResult::Draw(DrawReason::Agreement), &mut out)?;
                Ok(out)
            }
        }
    }

    pub(super) fn claim_draw(&mut self, side: Color) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        if side != self.position.turn() {
            return Err(PlayError::NotSideToMove { side });
        }
        let Some(reason) = self.claimable_draw() else {
            return Err(PlayError::DrawNotClaimable);
        };
        let mut out = CoreResult::new();
        self.finish_game(GameResult::Draw(reason), &mut out)?;
        Ok(out)
    }

    pub(super) fn resolve_engine_failure(
        &mut self,
        choice: EngineFailureChoice,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        let (side, failure) = match &self.state {
            GameState::EngineThinking {
                side,
                paused: Some(failure),
            } => (*side, failure.clone()),
            _ => return Err(PlayError::NoEngineFailure),
        };
        let mut out = CoreResult::new();
        match choice {
            EngineFailureChoice::End => {
                let reason = end_reason(&failure);
                self.finish_game(win_for(!side, reason), &mut out)?;
            }
            EngineFailureChoice::Restart => {
                if let Some(paused_at) = self.paused_at.take() {
                    let paused = now.0.saturating_sub(paused_at.0);
                    self.clock_offset = self.clock_offset.saturating_add(paused);
                }
                self.active_token = None;
                out.events.push(GameEvent::EngineRestarted { side });
                self.start_engine_search(side, now, &mut out);
            }
        }
        Ok(out)
    }

    fn require_active(&self) -> Result<(), PlayError> {
        match self.state {
            GameState::SettingUp => Err(PlayError::NotStarted),
            GameState::Over(_) => Err(PlayError::GameOver),
            _ => Ok(()),
        }
    }
}

fn end_reason(failure: &EngineFailure) -> WinReason {
    match failure {
        EngineFailure::NoMove | EngineFailure::IllegalMove(_) => WinReason::IllegalMove,
        EngineFailure::Engine(_) | EngineFailure::Book(_) | EngineFailure::Unavailable => {
            WinReason::Abandonment
        }
    }
}
