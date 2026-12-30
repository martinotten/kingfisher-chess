//! End conditions, draws, resignation, abort and engine-failure decisions.

use super::run_clock::Timestamp;
use std::collections::HashMap;

use shakmaty::{Chess, Color, Position};

use super::describe_game::{
    DrawReason, EngineFailure, EngineFailureChoice, GameEvent, GameResult, GameState, WinReason,
};
use super::describe_setup::SidePlayer;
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
    pub(super) fn end_on_timeout(
        &mut self,
        now: Timestamp,
        out: &mut CoreResult,
    ) -> Result<(), PlayError> {
        let loser = self.position.turn();
        let winner = !loser;
        let result = if self.position.has_insufficient_material(winner) {
            GameResult::Draw(DrawReason::TimeoutCannotMate)
        } else {
            win_for(winner, WinReason::Timeout)
        };
        self.finish_game(result, now, out)
    }

    pub(super) fn check_automatic_end(
        &mut self,
        now: Timestamp,
        out: &mut CoreResult,
    ) -> Result<bool, PlayError> {
        let Some(result) = self.automatic_result() else {
            return Ok(false);
        };
        self.finish_game(result, now, out)?;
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

    pub(super) fn resign(&mut self, side: Color, now: Timestamp) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.end_on_timeout(now, &mut out)?;
            return Ok(out);
        }
        self.finish_game(win_for(!side, WinReason::Resignation), now, &mut out)?;
        Ok(out)
    }

    pub(super) fn abort(&mut self, now: Timestamp) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.end_on_timeout(now, &mut out)?;
            return Ok(out);
        }
        self.finish_game(GameResult::Aborted, now, &mut out)?;
        Ok(out)
    }

    pub(super) fn offer_draw(
        &mut self,
        side: Color,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.end_on_timeout(now, &mut out)?;
            return Ok(out);
        }
        if self.is_engine(side) || self.is_engine(!side) {
            return Err(PlayError::DrawOfferNotAllowed);
        }
        if self.draw_offer.is_some() {
            return Err(PlayError::DrawOfferPending);
        }
        self.draw_offer = Some(side);
        out.events.push(GameEvent::DrawOffered { by: side });
        Ok(out)
    }

    pub(super) fn accept_draw(
        &mut self,
        side: Color,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.end_on_timeout(now, &mut out)?;
            return Ok(out);
        }
        match self.draw_offer {
            None => Err(PlayError::NoDrawOffer),
            Some(by) if by == side => Err(PlayError::CannotAcceptOwnDrawOffer),
            Some(_) => {
                self.finish_game(GameResult::Draw(DrawReason::Agreement), now, &mut out)?;
                Ok(out)
            }
        }
    }

    pub(super) fn claim_draw(
        &mut self,
        side: Color,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        self.require_active()?;
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.end_on_timeout(now, &mut out)?;
            return Ok(out);
        }
        if side != self.position.turn() {
            return Err(PlayError::NotSideToMove { side });
        }
        let Some(reason) = self.claimable_draw() else {
            return Err(PlayError::DrawNotClaimable);
        };
        self.finish_game(GameResult::Draw(reason), now, &mut out)?;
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
                self.finish_game(win_for(!side, reason), now, &mut out)?;
            }
            EngineFailureChoice::Restart => {
                let paused_at = self.paused_at.take().unwrap_or(now);
                let paused = now.0.saturating_sub(paused_at.0);
                self.clock_offset = self.clock_offset.saturating_add(paused);
                let SidePlayer::Engine(engine) = self.side_player(side).clone() else {
                    return Err(PlayError::History);
                };
                self.active_token = None;
                out.events.push(GameEvent::EngineRestarted { side });
                let effect = self.start_engine_search(side, &engine, now);
                out.effects.push(effect);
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
        EngineFailure::NoMove | EngineFailure::IllegalMove { .. } => WinReason::IllegalMove,
        EngineFailure::Engine(_) | EngineFailure::Book(_) | EngineFailure::Unavailable => {
            WinReason::Abandonment
        }
    }
}
