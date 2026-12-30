//! Taking moves back, restoring position, repetition, tree, clocks and turn.

use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::run_clock::Timestamp;
use shakmaty::{Color, Position};

use super::describe_setup::SidePlayer;
use super::describe_game::{GameEvent, GameState, Takeback};
use super::error::PlayError;
use super::run_game::{key_of, CoreResult, GameCore};

impl GameCore {
    pub(super) fn take_back(
        &mut self,
        amount: Takeback,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        if self.state == GameState::SettingUp {
            return Err(PlayError::NotStarted);
        }
        let remove = self.removed_plies(amount)?;
        let keep = self.moves.len().saturating_sub(remove);
        let removed = self.moves.split_off(keep);
        let mut out = CoreResult::new();
        if let Some(token) = self.active_token.take() {
            out.effects
                .push(super::run_game::Effect::CancelSearch { token });
        }
        self.premove = None;
        self.draw_offer = None;
        self.paused_at = None;
        self.clock_offset = 0;
        for record in removed.iter().rev() {
            self.edit(Edit::Delete(record.node))?;
        }
        self.clear_result_tags()?;
        self.rebuild_position()?;
        self.clock.take_back(remove, now)?;
        out.events.push(GameEvent::MoveTakenBack {
            plies_removed: remove,
        });
        if !self.check_automatic_end(&mut out)? {
            self.enter_turn(now, &mut out);
        }
        Ok(out)
    }

    fn removed_plies(&self, amount: Takeback) -> Result<usize, PlayError> {
        let total = self.moves.len();
        if total <= self.prefix_plies {
            return Err(PlayError::NothingToTakeBack);
        }
        match amount {
            Takeback::ToPly(target) => {
                if target < self.prefix_plies || target >= total {
                    return Err(PlayError::TakebackOutOfRange {
                        target,
                        moves: total,
                        minimum: self.prefix_plies,
                    });
                }
                Ok(total.saturating_sub(target))
            }
            Takeback::Last => {
                let available = total.saturating_sub(self.prefix_plies);
                let pair = wants_pair(self, human_colour(self));
                let wanted = if pair { 2 } else { 1 };
                Ok(wanted.min(available))
            }
        }
    }

    fn rebuild_position(&mut self) -> Result<(), PlayError> {
        self.position = self.start.position().clone();
        self.counts.clear();
        self.counts.insert(key_of(&self.position), 1);
        for record in &self.moves {
            self.position = self
                .position
                .clone()
                .play(record.mv)
                .map_err(|_| PlayError::History)?;
            let key = key_of(&self.position);
            let count = self.counts.entry(key).or_insert(0);
            *count = count.saturating_add(1);
        }
        Ok(())
    }
}

fn human_colour(core: &GameCore) -> Option<Color> {
    match (&core.setup.white.player, &core.setup.black.player) {
        (SidePlayer::Person, SidePlayer::Engine(_)) => Some(Color::White),
        (SidePlayer::Engine(_), SidePlayer::Person) => Some(Color::Black),
        _ => None,
    }
}

fn wants_pair(core: &GameCore, human: Option<Color>) -> bool {
    match human {
        Some(colour) => core.position.turn() == colour,
        None => false,
    }
}
