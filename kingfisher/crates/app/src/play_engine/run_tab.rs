//! One play tab: setup form, start job, running game, rematch and close.

use kingfisher_domain::edit_tree::Revision;
use shakmaty::Move;
use shakmaty::uci::UciMove;

use super::collect_events::GameEvents;
use super::describe_form::{SetupEdit, SetupForm};
use super::describe_game::{BackgroundEvent, EngineFailureChoice, GameState, Takeback};
use super::describe_setup::GameSetup;
use super::describe_snapshot::{
    EngineChoice, GameContent, PlayScreen, PlaySessionId, PlaySnapshot, SetupView, StartFailure,
    StartFailureReason, start_failure,
};
use super::error::PlayError;
use super::play_game::PlayGame;
use super::remember_settings::{PlaySettings, SettingName};
use super::run_clock::Timestamp;
use crate::remember_choice::ChoiceStore;
use crate::run_jobs::Cancel;

/// One change the play view asks the tab to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayAction {
    /// Edit the setup form.
    EditSetup(SetupEdit),
    /// Start the prepared game.
    StartGame,
    /// Cancel a running start job.
    CancelStart,
    /// Play a person's move.
    PlayMove(Move),
    /// Queue a premove for the side not to move.
    QueuePremove(UciMove),
    /// Remove the queued premove.
    CancelPremove,
    /// Take back the last move.
    TakeBack,
    /// Resign for the side that resigns from the board.
    Resign,
    /// Abort the game.
    Abort,
    /// Offer a draw to the other person.
    OfferDraw,
    /// Accept the pending draw offer.
    AcceptDraw,
    /// Claim a threefold or fifty-move draw.
    ClaimDraw,
    /// Decide after an engine failure.
    ResolveFailure(EngineFailureChoice),
    /// Let the running clock reach the current time.
    Tick,
    /// Flip the board.
    Flip,
    /// Start a rematch with the same settings.
    PlayAgain,
}

/// A start request the composer runs as a job.
pub struct PlayStart {
    /// Session the started game belongs to.
    pub session: PlaySessionId,
    /// Validated setup for the new game.
    pub setup: GameSetup,
    /// Cancellation signal passed to the start job.
    pub cancel: Cancel,
}

/// A started game and its background event stream.
pub struct StartedGame {
    /// The running game.
    pub game: PlayGame,
    /// Replies of engines and opening book lookups.
    pub events: GameEvents,
}

/// What the composer must do after applying an action.
#[derive(Default)]
pub struct PlayEffects {
    /// Run this start job, or none.
    pub start: Option<PlayStart>,
    /// Cancel the running start job.
    pub cancel_start: bool,
    /// Close this old game in a job.
    pub close_game: Option<PlayGame>,
    /// Save these changed remembered settings.
    pub settings: Option<PlaySettings>,
}

/// Result of finishing a start job.
pub struct PlayFinished {
    /// Whether the result became the tab's game.
    pub accepted: bool,
    /// A stale game that must be closed and dropped.
    pub close: Option<PlayGame>,
}

enum Stage {
    Setup {
        failure: Option<StartFailure>,
    },
    Starting,
    Game {
        game: Box<PlayGame>,
        events: Option<GameEvents>,
        content: Box<GameContent>,
        revision: Revision,
    },
}

/// One play tab: form, active game, clocks, rematch and stale-event protection.
pub struct PlayTab {
    session_counter: u64,
    session: PlaySessionId,
    active_start: Option<PlaySessionId>,
    start_cancel: Option<Cancel>,
    form: SetupForm,
    remembered: PlaySettings,
    engines: Vec<EngineChoice>,
    flipped: bool,
    stage: Stage,
}

impl PlayTab {
    /// Creates a tab from remembered settings and installed engines.
    pub fn new(settings: PlaySettings, engines: Vec<EngineChoice>) -> Self {
        let mut form = SetupForm::from_settings(&settings);
        if settings == PlaySettings::default() {
            form = form.with_installed_opponent(&engines);
        }
        Self {
            session_counter: 0,
            session: PlaySessionId::new(0),
            active_start: None,
            start_cancel: None,
            form,
            remembered: settings,
            engines,
            flipped: false,
            stage: Stage::Setup { failure: None },
        }
    }

    /// Loads remembered settings from `store` and uses the first installed
    /// engine as the default opponent when nothing was stored yet.
    pub fn load(store: &dyn ChoiceStore, engines: Vec<EngineChoice>) -> (Self, Vec<SettingName>) {
        let loaded = PlaySettings::load(store);
        let mut form = SetupForm::from_settings(&loaded.settings);
        if !loaded.stored {
            form = form.with_installed_opponent(&engines);
        }
        let remembered = form.settings().unwrap_or(loaded.settings);
        let tab = Self {
            session_counter: 0,
            session: PlaySessionId::new(0),
            active_start: None,
            start_cancel: None,
            form,
            remembered,
            engines,
            flipped: false,
            stage: Stage::Setup { failure: None },
        };
        (tab, loaded.replaced)
    }

    /// Replaces the installed engines shown in the setup form.
    pub fn set_engines(&mut self, engines: Vec<EngineChoice>) {
        self.engines = engines;
    }

    /// The last saved remembered settings.
    pub fn remembered_settings(&self) -> &PlaySettings {
        &self.remembered
    }

    /// Describes the tab for the view at `now`.
    pub fn snapshot(&self, now: Timestamp) -> PlaySnapshot {
        let screen = match &self.stage {
            Stage::Setup { failure } => PlayScreen::Setup(SetupView {
                form: self.form.clone(),
                problems: self.form.problems_with(&self.engines),
                failure: failure.clone(),
            }),
            Stage::Starting => PlayScreen::Starting,
            Stage::Game { game, content, .. } => {
                PlayScreen::Game(game.snapshot_with(now, self.flipped, content))
            }
        };
        PlaySnapshot {
            session: self.session,
            screen,
            engines: self.engines.clone(),
        }
    }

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
        if self.active_start.take().is_some() && matches!(self.stage, Stage::Starting) {
            self.stage = Stage::Setup { failure: None };
            effects.cancel_start = true;
        }
    }

    fn next_session(&mut self) -> PlaySessionId {
        self.session_counter = self.session_counter.saturating_add(1);
        self.session = PlaySessionId::new(self.session_counter);
        self.session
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
            _ => return Ok(()),
        }
        refresh_content(game, content, revision);
        Ok(())
    }

    /// Applies one background reply, ignoring replies from older games.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the game refuses the reply.
    pub fn apply_background(
        &mut self,
        session: PlaySessionId,
        event: BackgroundEvent,
        now: Timestamp,
    ) -> Result<(), PlayError> {
        if session != self.session {
            return Ok(());
        }
        let Stage::Game {
            game,
            content,
            revision,
            ..
        } = &mut self.stage
        else {
            return Ok(());
        };
        match game.apply_background(event, now) {
            Ok(_) => {
                refresh_content(game, content, revision);
                Ok(())
            }
            Err(PlayError::StaleBackground { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Finishes a start job and keeps or closes its game.
    pub fn finish_start(
        &mut self,
        session: PlaySessionId,
        result: Result<StartedGame, PlayError>,
        _now: Timestamp,
    ) -> PlayFinished {
        let current = self.active_start == Some(session) && matches!(self.stage, Stage::Starting);
        if !current {
            return PlayFinished {
                accepted: false,
                close: match result {
                    Ok(started) => Some(started.game),
                    Err(_) => None,
                },
            };
        }
        self.active_start = None;
        self.start_cancel = None;
        match result {
            Ok(started) => {
                let content = started.game.content();
                let revision = started.game.revision();
                self.stage = Stage::Game {
                    game: Box::new(started.game),
                    events: Some(started.events),
                    content: Box::new(content),
                    revision,
                };
                PlayFinished {
                    accepted: true,
                    close: None,
                }
            }
            Err(PlayError::StartCancelled) => {
                self.stage = Stage::Setup { failure: None };
                PlayFinished {
                    accepted: false,
                    close: None,
                }
            }
            Err(error) => {
                let failure = start_failure(error, &self.form);
                self.stage = Stage::Setup { failure };
                PlayFinished {
                    accepted: false,
                    close: None,
                }
            }
        }
    }

    /// Takes the background event stream of the running game.
    pub fn take_events(&mut self) -> Option<GameEvents> {
        let Stage::Game { events, .. } = &mut self.stage else {
            return None;
        };
        events.take()
    }

    /// Stops the start job and engine processes of this tab.
    pub async fn close(mut self) {
        if let Some(cancel) = self.start_cancel.take() {
            cancel.cancel();
        }
        self.active_start = None;
        if let Stage::Game { game, .. } = self.stage {
            (*game).close().await;
        }
    }
}

fn refresh_content(game: &PlayGame, content: &mut GameContent, revision: &mut Revision) {
    let next = game.revision();
    if next != *revision {
        *revision = next;
        *content = game.content();
    }
}
