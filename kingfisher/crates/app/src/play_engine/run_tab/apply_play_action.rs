//! Applying setup and game actions to a play tab.

use super::super::describe_form::SetupEdit;
use super::super::describe_game::{GameState, Takeback};
use super::super::describe_snapshot::{PlaySessionId, StartFailure, StartFailureReason};
use super::super::describe_tab_actions::{PlayAction, PlayEffects, PlayStart};
use super::super::error::PlayError;
use super::super::run_clock::Timestamp;
use super::PlayTab;
use super::Stage;
use super::refresh_content;
use crate::run_jobs::Cancel;

impl PlayTab {
    /// Applies one action and reports the work the composer must run.
    ///
    /// # Errors
    ///
    /// Returns the typed error of a game action that refused the change.
    pub fn apply(
        &mut self,
        action: &PlayAction,
        now: Timestamp,
        date: &str,
    ) -> Result<PlayEffects, PlayError> {
        let mut effects = PlayEffects::default();
        match action {
            PlayAction::EditSetup(edit) => self.edit_setup(edit, &mut effects),
            PlayAction::StartGame => self.start_game(date, &mut effects),
            PlayAction::CancelStart => self.cancel_start(&mut effects),
            PlayAction::Flip => self.flipped = !self.flipped,
            PlayAction::Analyse => self.analyse_finished(&mut effects),
            PlayAction::PlayAgain => self.play_again(date, &mut effects)?,
            _ => self.apply_game(action, now)?,
        }
        Ok(effects)
    }

    fn edit_setup(&mut self, edit: &SetupEdit, effects: &mut PlayEffects) {
        if !matches!(self.stage, Stage::Setup { .. }) {
            return;
        }
        self.form.apply(edit.clone());
        if let Stage::Setup { failure } = &mut self.stage {
            *failure = None;
        }
        if let Some(settings) = self.form.settings()
            && settings != self.remembered
        {
            self.remembered = settings.clone();
            effects.settings = Some(settings);
        }
    }

    fn start_game(&mut self, date: &str, effects: &mut PlayEffects) {
        if !matches!(self.stage, Stage::Setup { .. }) {
            return;
        }
        match self.form.setup_for(date.to_owned(), &self.engines) {
            Ok(setup) => {
                let session = self.next_session();
                let cancel = Cancel::new();
                self.active_start = Some(session);
                self.start_cancel = Some(cancel.clone());
                self.stage = Stage::Starting;
                effects.start = Some(PlayStart {
                    session,
                    setup,
                    cancel,
                });
            }
            Err(mut problems) => {
                let first = problems.remove(0);
                self.stage = Stage::Setup {
                    failure: Some(StartFailure {
                        field: first.field,
                        reason: StartFailureReason::Setup(first.problem),
                    }),
                };
            }
        }
    }

    fn cancel_start(&mut self, effects: &mut PlayEffects) {
        if let Some(cancel) = self.start_cancel.take() {
            cancel.cancel();
        }
        if matches!(self.stage, Stage::Starting) {
            self.active_start = None;
            self.stage = Stage::Setup { failure: None };
            effects.cancel_start = true;
        }
    }

    fn next_session(&mut self) -> PlaySessionId {
        self.session_counter = self.session_counter.saturating_add(1);
        self.session = PlaySessionId::new(self.session_counter);
        self.session
    }

    fn analyse_finished(&mut self, effects: &mut PlayEffects) {
        let Stage::Game { game, .. } = &self.stage else {
            return;
        };
        if !matches!(game.state(), GameState::Over(_)) {
            return;
        }
        let old = std::mem::replace(&mut self.stage, Stage::Setup { failure: None });
        if let Stage::Game { game, .. } = old {
            effects.hand_over = Some(game.tree());
            effects.close_game = Some(*game);
        }
        self.active_start = None;
        self.start_cancel = None;
    }

    fn play_again(&mut self, date: &str, effects: &mut PlayEffects) -> Result<(), PlayError> {
        let Stage::Game { game, .. } = &self.stage else {
            return Ok(());
        };
        if !matches!(game.state(), GameState::Over(_)) {
            return Ok(());
        }
        let setup = game.rematch_setup(date.to_owned());
        let session = self.next_session();
        let old = std::mem::replace(&mut self.stage, Stage::Starting);
        if let Stage::Game { game, .. } = old {
            effects.hand_over = Some(game.tree());
            effects.close_game = Some(*game);
        }
        let cancel = Cancel::new();
        self.active_start = Some(session);
        self.start_cancel = Some(cancel.clone());
        effects.start = Some(PlayStart {
            session,
            setup,
            cancel,
        });
        Ok(())
    }

    fn apply_game(&mut self, action: &PlayAction, now: Timestamp) -> Result<(), PlayError> {
        let Stage::Game {
            game,
            content,
            revision,
            ..
        } = &mut self.stage
        else {
            return Ok(());
        };
        match action {
            PlayAction::PlayMove(mv) => {
                game.make_move(*mv, now)?;
            }
            PlayAction::QueuePremove(uci) => {
                game.set_premove(*uci)?;
            }
            PlayAction::CancelPremove => {
                game.cancel_premove()?;
            }
            PlayAction::TakeBack => {
                game.take_back(Takeback::Last, now)?;
            }
            PlayAction::Resign => {
                game.resign_now(now)?;
            }
            PlayAction::Abort => {
                game.abort(now)?;
            }
            PlayAction::OfferDraw => {
                game.offer_draw_now(now)?;
            }
            PlayAction::AcceptDraw => {
                game.accept_draw_now(now)?;
            }
            PlayAction::ClaimDraw => {
                game.claim_draw_now(now)?;
            }
            PlayAction::ResolveFailure(choice) => {
                game.resolve_engine_failure(*choice, now)?;
            }
            PlayAction::Tick => {
                if !matches!(game.state(), GameState::SettingUp | GameState::Over(_)) {
                    game.tick(now)?;
                }
            }
            PlayAction::EditSetup(_)
            | PlayAction::StartGame
            | PlayAction::CancelStart
            | PlayAction::Flip
            | PlayAction::Analyse
            | PlayAction::PlayAgain => {}
        }
        refresh_content(game.as_ref(), content, revision);
        Ok(())
    }
}
