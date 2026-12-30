//! Translating board intents, field edits and commands into play actions.

use gpui::{App, Context, WeakEntity, Window};
use kingfisher_app::play_engine::{
    EngineChoice, EngineFailureChoice, GameState, PlayScreen, PlayerForm, SetupEdit, SetupError,
    SetupField, SetupForm, SetupProblem, SideSlot,
};
use shakmaty::uci::UciMove;

use super::PlayEngineView;
use super::build_commands::CommandId;
use super::build_inputs::{FieldInput, edit_for};
use super::connect_play::{PlayAction, PlayEvent};
use crate::enter_move::Intent;
use crate::translate_text::Language;

pub(super) fn request_intent(
    weak: &WeakEntity<PlayEngineView>,
    intent: Intent,
    window: &mut Window,
    cx: &mut App,
) {
    let weak = weak.clone();
    window.defer(cx, move |window, cx| {
        if let Some(view) = weak.upgrade() {
            view.update(cx, |view, cx| view.handle_intent(&intent, window, cx));
        }
    });
}

impl PlayEngineView {
    pub(super) fn handle_intent(
        &mut self,
        intent: &Intent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *intent {
            Intent::Move(mv) => {
                if self.person_to_move() {
                    self.send_action(&PlayAction::PlayMove(mv), cx);
                }
            }
            Intent::QueuePremove(premove) => {
                if self.premove_allowed() {
                    let uci = UciMove::Normal {
                        from: premove.from,
                        to: premove.to,
                        promotion: premove.promotion,
                    };
                    self.send_action(&PlayAction::QueuePremove(uci), cx);
                }
            }
            Intent::DrawCircle { .. } | Intent::DrawArrow { .. } => {}
        }
    }

    fn person_to_move(&self) -> bool {
        matches!(
            self.snapshot.as_ref().map(|item| &item.screen),
            Some(PlayScreen::Game(game)) if matches!(game.state, GameState::WhoseTurn(_))
        )
    }

    fn premove_allowed(&self) -> bool {
        matches!(
            self.snapshot.as_ref().map(|item| &item.screen),
            Some(PlayScreen::Game(game)) if game.premove_allowed
        )
    }

    pub(super) fn send_action(&mut self, action: &PlayAction, cx: &mut Context<Self>) {
        match self.access.update(cx, action) {
            Ok(Some(next)) => {
                self.action_error = None;
                self.install_snapshot(&next, cx);
            }
            Ok(None) => self.clear_snapshot(cx),
            Err(error) => {
                self.action_error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn apply_edit(&mut self, edit: SetupEdit, cx: &mut Context<Self>) {
        self.send_action(&PlayAction::EditSetup(edit), cx);
    }

    pub(super) fn change_field(&mut self, field: FieldInput, text: String, cx: &mut Context<Self>) {
        self.apply_edit(edit_for(field, text), cx);
    }

    pub(super) fn start_game(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let PlayScreen::Setup(ref form) = snapshot.screen else {
            return;
        };
        if !self.setup_problems(form, &snapshot.engines).is_empty() {
            self.show_start_summary = true;
            cx.notify();
            return;
        }
        self.show_start_summary = false;
        self.send_action(&PlayAction::StartGame, cx);
    }

    pub(super) fn setup_problems(
        &self,
        form: &SetupForm,
        engines: &[EngineChoice],
    ) -> Vec<SetupError> {
        let mut problems = form.problems();
        for slot in [SideSlot::First, SideSlot::Second] {
            let PlayerForm::Engine {
                binary: Some(binary),
                ..
            } = &form.side(slot).player
            else {
                continue;
            };
            if engines.iter().any(|choice| &choice.binary == binary) {
                continue;
            }
            let field = match slot {
                SideSlot::First => SetupField::FirstPlayer,
                SideSlot::Second => SetupField::SecondPlayer,
            };
            if !problems.iter().any(|error| error.field == field) {
                problems.push(SetupError {
                    field,
                    problem: SetupProblem::EmptyEnginePath,
                });
            }
        }
        problems.sort_by_key(|error| field_order(error.field));
        problems
    }

    pub(super) fn execute_command(
        &mut self,
        id: CommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        if !self.command_entry(id, language, cx).enabled {
            return;
        }
        match id {
            CommandId::StartGame => self.start_game(window, cx),
            CommandId::InstallEngine => self.emit_event(PlayEvent::InstallEngine, cx),
            CommandId::Flip => self.run_game_action(&PlayAction::Flip, window, cx),
            CommandId::TakeBack => self.run_game_action(&PlayAction::TakeBack, window, cx),
            CommandId::Resign => self.open_resign(window, cx),
            CommandId::Abort => self.run_game_action(&PlayAction::Abort, window, cx),
            CommandId::CancelPremove => {
                self.run_game_action(&PlayAction::CancelPremove, window, cx);
            }
            CommandId::Analyse => self.emit_event(PlayEvent::OpenAnalysis, cx),
            CommandId::PlayAgain => self.run_game_action(&PlayAction::PlayAgain, window, cx),
            CommandId::RestartEngine => {
                self.run_game_action(
                    &PlayAction::ResolveFailure(EngineFailureChoice::Restart),
                    window,
                    cx,
                );
            }
            CommandId::EndGame => {
                self.run_game_action(
                    &PlayAction::ResolveFailure(EngineFailureChoice::End),
                    window,
                    cx,
                );
            }
        }
    }

    fn run_game_action(
        &mut self,
        action: &PlayAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_action(action, cx);
        self.focus_board(window, cx);
    }

    pub(super) fn emit_event(&self, event: PlayEvent, cx: &mut App) {
        if let Some(handler) = &self.event_handler {
            handler(event, cx);
        }
    }
}

fn field_order(field: SetupField) -> u8 {
    match field {
        SetupField::FirstPlayer => 0,
        SetupField::SecondPlayer => 1,
        SetupField::FirstClock => 2,
        SetupField::SecondClock => 3,
        SetupField::StartPosition => 4,
        SetupField::OpeningBook => 5,
        SetupField::Date => 6,
    }
}
