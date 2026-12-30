//! Taking moves back, restoring position, repetition, tree, clocks and turn.

use super::run_clock::Timestamp;
use kingfisher_domain::edit_tree::Edit;
use shakmaty::{Color, Position};

use super::check_game_end::key_of;
use super::describe_game::{GameEvent, GameState, Takeback};
use super::describe_setup::SidePlayer;
use super::error::PlayError;
use super::run_game::{CoreResult, GameCore};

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
        self.frozen_clock = None;
        for record in removed.iter().rev() {
            self.edit(Edit::Delete(record.node))?;
        }
        self.clear_result_tags()?;
        self.rebuild_position()?;
        self.clock.take_back(remove, now)?;
        out.events.push(GameEvent::MoveTakenBack {
            plies_removed: remove,
        });
        self.enter_turn(now, &mut out);
        Ok(out)
    }

    /// Whether taking back the last move is available right now.
    pub(super) fn can_take_back(&self) -> bool {
        !matches!(self.state, GameState::SettingUp | GameState::Over(_))
            && self.removed_plies(Takeback::Last).is_ok()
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
            Takeback::Last => match human_colour(self) {
                Some(person) => person_last_move(self, person, total),
                None => Ok(1.min(total.saturating_sub(self.prefix_plies))),
            },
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

fn person_last_move(core: &GameCore, person: Color, total: usize) -> Result<usize, PlayError> {
    let start_turn = core.start.position().turn();
    let Some(index) = (core.prefix_plies..total)
        .rev()
        .find(|index| mover_at(start_turn, *index) == person)
    else {
        return Err(PlayError::NothingToTakeBack);
    };
    Ok(total.saturating_sub(index))
}

fn mover_at(start_turn: Color, index: usize) -> Color {
    if index.is_multiple_of(2) {
        start_turn
    } else {
        !start_turn
    }
}
