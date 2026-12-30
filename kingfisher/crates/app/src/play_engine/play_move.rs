//! Player moves, engine replies, premoves and the per-move pipeline.

use super::run_clock::{ClockError, ClockTimes, Millis, Timestamp};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Color, Move, Position};

use super::check_game_end::key_of;
use super::describe_game::{EngineFailure, EngineReply, GameEvent, GameState};
use crate::run_engine::BestMove;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MoveEnd {
    Continue,
    Ended,
}
use super::error::PlayError;
use super::run_game::{CoreResult, GameCore, Premove};

impl GameCore {
    pub(super) fn premove(&self) -> Option<UciMove> {
        self.premove.map(|premove| premove.mv)
    }

    pub(super) fn player_move(
        &mut self,
        mv: Move,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        match &self.state {
            GameState::SettingUp => return Err(PlayError::NotStarted),
            GameState::Over(_) => return Err(PlayError::GameOver),
            GameState::EngineThinking {
                paused: Some(_), ..
            } => {
                return Err(PlayError::EnginePaused);
            }
            GameState::EngineThinking { .. } => return Err(PlayError::NotPlayersTurn),
            GameState::WhoseTurn(_) => {}
        }
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.end_on_timeout(now, &mut out)?;
            return Ok(out);
        }
        if !self.position.is_legal(mv) {
            return Err(PlayError::IllegalMove);
        }
        if self.play_legal_move(mv, now, &mut out)? == MoveEnd::Continue {
            self.resolve_premove_and_turn(now, &mut out)?;
        }
        Ok(out)
    }

    pub(super) fn engine_reply(
        &mut self,
        reply: EngineReply,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        let side = self.expect_engine_token(reply.token)?;
        if reply.side != side {
            return Err(PlayError::StaleBackground { token: reply.token });
        }
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.active_token = None;
            self.end_on_timeout(now, &mut out)?;
            return Ok(out);
        }
        self.active_token = None;
        match reply.result {
            Ok(end) => match end.best_move {
                BestMove::Move(mv) if self.position.is_legal(mv) => {
                    if self.play_legal_move(mv, now, &mut out)? == MoveEnd::Continue {
                        self.resolve_premove_and_turn(now, &mut out)?;
                    }
                }
                BestMove::Move(mv) => {
                    let failed = self.fail_engine(
                        side,
                        EngineFailure::IllegalMove {
                            text: mv.to_string(),
                        },
                        now,
                    );
                    out.events.extend(failed.events);
                }
                BestMove::Illegal { text } => {
                    let failed = self.fail_engine(side, EngineFailure::IllegalMove { text }, now);
                    out.events.extend(failed.events);
                }
                BestMove::None => {
                    let failed = self.fail_engine(side, EngineFailure::NoMove, now);
                    out.events.extend(failed.events);
                }
            },
            Err(error) => {
                let failed = self.fail_engine(side, EngineFailure::Engine(error), now);
                out.events.extend(failed.events);
            }
        }
        Ok(out)
    }

    fn play_legal_move(
        &mut self,
        mv: Move,
        now: Timestamp,
        out: &mut CoreResult,
    ) -> Result<MoveEnd, PlayError> {
        let side = self.position.turn();
        let remaining = self.press_clock(side, now, out)?;
        let Some(remaining) = remaining else {
            return Ok(MoveEnd::Ended);
        };
        let mut next = self.position.clone();
        let san = SanPlus::from_move_and_play_unchecked(&mut next, mv).to_string();
        self.position = next;
        let key = key_of(&self.position);
        let count = self.counts.entry(key).or_insert(0);
        *count = count.saturating_add(1);
        let node = self.play_tree_node(mv)?;
        self.set_move_clock(node, remaining)?;
        self.moves.push(super::run_game::MoveRecord { mv, node });
        if self.draw_offer.is_some_and(|offerer| offerer != side) {
            self.draw_offer = None;
        }
        out.events.push(GameEvent::MovePlayed { side, mv, san });
        if self.check_automatic_end(now, out)? {
            Ok(MoveEnd::Ended)
        } else {
            Ok(MoveEnd::Continue)
        }
    }

    fn press_clock(
        &mut self,
        side: Color,
        now: Timestamp,
        out: &mut CoreResult,
    ) -> Result<Option<Option<Millis>>, PlayError> {
        let at = self.effective_now(now);
        match self.clock.press(side, at) {
            Ok(()) => Ok(Some(remaining_for(self.clock.remaining(at), side))),
            Err(ClockError::TimeExpired { .. }) => {
                self.end_on_timeout(now, out)?;
                Ok(None)
            }
            Err(error) => Err(PlayError::Clock(error)),
        }
    }

    fn resolve_premove_and_turn(
        &mut self,
        now: Timestamp,
        out: &mut CoreResult,
    ) -> Result<(), PlayError> {
        if let Some(premove) = self.premove.take()
            && premove.color == self.position.turn()
            && self.try_premove(premove.mv, now, out)? == MoveEnd::Ended
        {
            return Ok(());
        }
        self.enter_turn(now, out);
        Ok(())
    }

    fn try_premove(
        &mut self,
        premove: UciMove,
        now: Timestamp,
        out: &mut CoreResult,
    ) -> Result<MoveEnd, PlayError> {
        match premove.to_move(&self.position) {
            Ok(mv) => self.play_legal_move(mv, now, out),
            Err(_) => {
                out.events.push(GameEvent::PremoveRejected { premove });
                Ok(MoveEnd::Continue)
            }
        }
    }

    pub(super) fn set_premove(&mut self, premove: UciMove) -> Result<CoreResult, PlayError> {
        match &self.state {
            GameState::SettingUp => return Err(PlayError::NotStarted),
            GameState::Over(_) => return Err(PlayError::GameOver),
            GameState::EngineThinking {
                paused: Some(_), ..
            } => {
                return Err(PlayError::EnginePaused);
            }
            _ => {}
        }
        if !matches!(premove, UciMove::Normal { .. }) {
            return Err(PlayError::InvalidPremove);
        }
        let turn = self.position.turn();
        if !self.is_engine(turn) || self.is_engine(!turn) {
            return Err(PlayError::PremoveNotAllowed);
        }
        self.premove = Some(Premove {
            color: !turn,
            mv: premove,
        });
        Ok(CoreResult::new())
    }

    pub(super) fn cancel_premove(&mut self) -> Result<CoreResult, PlayError> {
        match &self.state {
            GameState::SettingUp => return Err(PlayError::NotStarted),
            GameState::Over(_) => return Err(PlayError::GameOver),
            _ => {}
        }
        if self.premove.take().is_none() {
            return Err(PlayError::NoPremove);
        }
        Ok(CoreResult::new())
    }

    pub(super) fn tick(&mut self, now: Timestamp) -> Result<CoreResult, PlayError> {
        let mut out = CoreResult::new();
        match &self.state {
            GameState::SettingUp => return Err(PlayError::NotStarted),
            GameState::Over(_) => return Err(PlayError::GameOver),
            GameState::EngineThinking {
                paused: Some(_), ..
            } => return Ok(out),
            _ => {}
        }
        if self.clock.flagged(self.effective_now(now)).is_some() {
            self.end_on_timeout(now, &mut out)?;
        }
        Ok(out)
    }
}

fn remaining_for(times: ClockTimes, side: Color) -> Option<Millis> {
    match side {
        Color::White => times.white,
        Color::Black => times.black,
    }
}
