//! One play tab: setup form, start job, running game, rematch and close.

mod apply_play_action;
mod describe_play_closing;

use super::describe_form::{SetupEdit, SetupForm, StartKind};
use super::describe_game::{BackgroundEvent, GameState};
use super::describe_snapshot::{
    EngineChoice, GameContent, PlayScreen, PlaySessionId, PlaySnapshot, SetupView, StartFailure,
};
use super::describe_tab_actions::{PlayFinished, StartedGame};
use super::error::PlayError;
use super::locate_failure_field::start_failure;
use super::port::{PlayEventStream, PlaySession};
use super::remember_settings::{PlaySettings, SettingName};
use super::run_clock::Timestamp;
use crate::remember_choice::ChoiceStore;
use crate::run_jobs::Cancel;
use kingfisher_domain::edit_tree::Revision;

enum Stage {
    Setup {
        failure: Option<StartFailure>,
    },
    Starting,
    Game {
        game: Box<dyn PlaySession>,
        events: Option<Box<dyn PlayEventStream>>,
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
    fn from_form(form: SetupForm, remembered: PlaySettings, engines: Vec<EngineChoice>) -> Self {
        Self {
            session_counter: 0,
            session: PlaySessionId::new(0),
            active_start: None,
            start_cancel: None,
            form,
            remembered,
            engines,
            flipped: false,
            stage: Stage::Setup { failure: None },
        }
    }

    /// Creates a tab from remembered settings and installed engines.
    pub fn new(settings: PlaySettings, engines: Vec<EngineChoice>) -> Self {
        let mut form = SetupForm::from_settings(&settings);
        if settings == PlaySettings::default() {
            form = form.with_installed_opponent(&engines);
        }
        Self::from_form(form, settings, engines)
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
        (Self::from_form(form, remembered, engines), loaded.replaced)
    }

    /// Loads remembered settings and starts the setup form at `fen`.
    pub fn load_at_fen(
        store: &dyn ChoiceStore,
        engines: Vec<EngineChoice>,
        fen: String,
    ) -> (Self, Vec<SettingName>) {
        let (mut tab, replaced) = Self::load(store, engines);
        tab.form.apply(SetupEdit::SetStartKind(StartKind::Fen));
        tab.form.apply(SetupEdit::SetFen(fen));
        (tab, replaced)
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
                refresh_content(game.as_ref(), content, revision);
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
        now: Timestamp,
    ) -> PlayFinished {
        let current = self.active_start == Some(session) && matches!(self.stage, Stage::Starting);
        if !current {
            return PlayFinished {
                accepted: false,
                close: result.ok().map(|started| started.game),
            };
        }
        self.active_start = None;
        self.start_cancel = None;
        match result {
            Ok(mut started) => {
                if matches!(started.game.state(), GameState::SettingUp)
                    && let Err(error) = started.game.begin(now)
                {
                    let failure = start_failure(error, &self.form);
                    self.stage = Stage::Setup { failure };
                    return PlayFinished {
                        accepted: false,
                        close: Some(started.game),
                    };
                }
                let content = started.game.content();
                let revision = started.game.revision();
                self.stage = Stage::Game {
                    game: started.game,
                    events: Some(started.events),
                    content: Box::new(content),
                    revision,
                };
                PlayFinished {
                    accepted: true,
                    close: None,
                }
            }
            Err(error) => {
                let failure = match error {
                    PlayError::StartCancelled => None,
                    error => start_failure(error, &self.form),
                };
                self.stage = Stage::Setup { failure };
                PlayFinished {
                    accepted: false,
                    close: None,
                }
            }
        }
    }

    /// Takes the background event stream of the running game.
    pub fn take_events(&mut self) -> Option<Box<dyn PlayEventStream>> {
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
            game.close().await;
        }
    }
}

fn refresh_content(game: &dyn PlaySession, content: &mut GameContent, revision: &mut Revision) {
    let next = game.revision();
    if next != *revision {
        *revision = next;
        *content = game.content();
    }
}
