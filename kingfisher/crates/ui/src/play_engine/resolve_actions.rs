//! Translating board intents, field edits and commands into play actions.

use gpui::{App, Context, WeakEntity, Window};
use kingfisher_app::play_engine::{
    EngineFailureChoice, GameState, PlayAction, PlayScreen, SetupEdit,
};
use shakmaty::uci::UciMove;

use super::ConfirmDialog;
use super::PlayEngineView;
use super::build_commands::CommandId;
use super::build_inputs::{FieldInput, edit_for};
use super::connect_play::PlayEvent;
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
        let _ = weak.upgrade().map(|view| {
            view.update(cx, |view, cx| view.handle_intent(&intent, window, cx));
        });
    });
}

impl PlayEngineView {
    pub(super) fn handle_intent(
        &mut self,
        intent: &Intent,
        window: &mut Window,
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
            // There is nothing to draw in a game: the right button gives a premove up.
            Intent::DrawCircle { .. } | Intent::DrawArrow { .. } => {
                self.execute_command(CommandId::CancelPremove, window, cx);
            }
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
        let on_setup = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| matches!(snapshot.screen, PlayScreen::Setup(_)));
        if !on_setup {
            return;
        }
        self.show_start_summary = true;
        self.send_action(&PlayAction::StartGame, cx);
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
            CommandId::CancelStart => self.send_action(&PlayAction::CancelStart, cx),
            CommandId::InstallEngine => self.emit_event(PlayEvent::InstallEngine, cx),
            CommandId::Flip => self.run_game_action(&PlayAction::Flip, window, cx),
            CommandId::TakeBack => self.run_game_action(&PlayAction::TakeBack, window, cx),
            CommandId::Resign => self.open_dialog(ConfirmDialog::Resign, window, cx),
            CommandId::Abort => self.execute_abort(window, cx),
            CommandId::OfferDraw => self.open_dialog(ConfirmDialog::DrawOffer, window, cx),
            CommandId::AcceptDraw => self.run_game_action(&PlayAction::AcceptDraw, window, cx),
            CommandId::ClaimDraw => self.run_game_action(&PlayAction::ClaimDraw, window, cx),
            CommandId::CancelPremove => {
                self.run_game_action(&PlayAction::CancelPremove, window, cx);
            }
            CommandId::Analyse => self.run_game_action(&PlayAction::Analyse, window, cx),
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

    fn execute_abort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asks = self.abort_asks();
        if asks {
            self.open_dialog(ConfirmDialog::Abort, window, cx);
        } else {
            self.run_game_action(&PlayAction::Abort, window, cx);
        }
    }

    fn abort_asks(&self) -> bool {
        matches!(
            self.snapshot.as_ref().map(|item| &item.screen),
            Some(PlayScreen::Game(game)) if game.abort_asks
        )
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
        let _ = self
            .event_handler
            .as_ref()
            .map(|handler| handler(event, cx));
    }
}
