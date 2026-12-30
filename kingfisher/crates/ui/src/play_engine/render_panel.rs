//! The side panel of the game: status, actions, failure, result and moves.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{EngineFailure, GameResult, GameSnapshot, GameState};
use shakmaty::Color;

use super::PlayEngineView;
use super::build_commands::{CommandId, command_slug};
use super::translate_errors::{
    engine_failure_text, play_error_problem, result_outcome_text, result_reason_text,
};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::{Notice, Problem, aria_label, render_notice};
use crate::translate_text::{Language, tr, tr_args};

impl PlayEngineView {
    pub(super) fn render_panel(
        &self,
        game: &GameSnapshot,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut panel = div()
            .id("play-panel")
            .debug_selector(|| "play-panel".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "play.game.label"))
            .flex()
            .flex_col()
            .min_w(px(320.0))
            .min_h(px(0.0))
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel);
        if stacked {
            panel = panel.flex_none();
        } else {
            panel = panel.flex_1().h_full();
        }
        if let Some(error) = self.render_action_error(cx) {
            panel = panel.child(error);
        }
        if let Some(status) = self.render_status(game, cx) {
            panel = panel.child(status);
        }
        panel = panel.child(self.render_actions(game, cx));
        if let Some(premove) = self.render_premove(game, cx) {
            panel = panel.child(premove);
        }
        panel.child(self.render_moves(game, stacked, cx))
    }

    fn render_action_error(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let error = self.action_error.as_ref()?;
        let language = Language::current(cx);
        let problem = play_error_problem(language, error);
        Some(render_notice(
            cx,
            Notice {
                id: "play-action-error",
                dismiss_id: "play-action-error-dismiss",
                problem: &problem,
            },
            cx.listener(|view, _, _, cx| {
                view.action_error = None;
                cx.notify();
            }),
        ))
    }

    fn render_premove(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let premove = game.premove.as_ref()?;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let text = tr_args!(
            language,
            "play.status.premove",
            "move" => premove.to_string()
        );
        Some(
            div()
                .id("play-premove")
                .debug_selector(|| "play-premove".to_owned())
                .role(Role::Status)
                .aria_label(text.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(text),
        )
    }

    fn render_status(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        match &game.state {
            GameState::EngineThinking {
                side,
                paused: Some(failure),
            } => {
                let name = side_name(game, *side);
                Some(self.render_failure(&name, failure, cx))
            }
            GameState::Over(result) => Some(self.render_result(*result, game, cx)),
            other => {
                let text = match other {
                    GameState::SettingUp => tr!(language, "play.status.setting_up").to_owned(),
                    GameState::WhoseTurn(Color::White) => {
                        tr!(language, "play.status.white_to_move").to_owned()
                    }
                    GameState::WhoseTurn(Color::Black) => {
                        tr!(language, "play.status.black_to_move").to_owned()
                    }
                    GameState::EngineThinking { side, paused: None } => {
                        let name = side_name(game, *side);
                        tr_args!(language, "play.status.thinking", "name" => name)
                    }
                    GameState::EngineThinking {
                        paused: Some(_), ..
                    }
                    | GameState::Over(_) => String::new(),
                };
                Some(
                    div()
                        .id("play-status")
                        .debug_selector(|| "play-status".to_owned())
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .text_size(px(theme.text.md))
                        .text_color(theme.palette.text)
                        .child(text),
                )
            }
        }
    }

    fn render_failure(
        &self,
        side_name: &str,
        failure: &EngineFailure,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let message = engine_failure_text(language, failure);
        let action = tr!(language, "play.engine_failure.action");
        let heading = tr_args!(
            language,
            "play.engine_failure.title",
            "name" => side_name
        );
        let texts = FailureTexts {
            heading,
            message,
            action,
        };
        failure_box(theme, language, texts).child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme.spacing.xs))
                .child(self.command_button(CommandId::RestartEngine, ButtonKind::Primary, cx))
                .child(self.command_button(CommandId::EndGame, ButtonKind::Secondary, cx)),
        )
    }

    fn render_result(
        &self,
        result: GameResult,
        _game: &GameSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let outcome = result_outcome_text(language, result);
        let reason = result_reason_text(language, result);
        let aria = tr_args!(
            language,
            "play.result.aria",
            "outcome" => outcome,
            "reason" => reason
        );
        div()
            .id("play-result")
            .debug_selector(|| "play-result".to_owned())
            .role(Role::Status)
            .aria_label(aria)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.accent)
            .bg(theme.palette.panel_hover)
            .child(
                div()
                    .id("play-result-title")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(outcome)
                    .text_size(px(theme.text.lg))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.palette.text)
                    .child(outcome),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(reason),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme.spacing.xs))
                    .child(self.command_button(CommandId::Analyse, ButtonKind::Primary, cx))
                    .child(self.command_button(CommandId::PlayAgain, ButtonKind::Secondary, cx)),
            )
    }

    fn render_actions(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let mut actions = div()
            .id("play-actions")
            .debug_selector(|| "play-actions".to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full();
        let active = game.resign_side.is_some();
        if active {
            actions = actions
                .child(self.command_button(CommandId::TakeBack, ButtonKind::Secondary, cx))
                .child(self.command_button(CommandId::Resign, ButtonKind::Secondary, cx))
                .child(self.command_button(CommandId::Abort, ButtonKind::Secondary, cx));
            if game.premove.is_some() {
                actions = actions.child(self.command_button(
                    CommandId::CancelPremove,
                    ButtonKind::Secondary,
                    cx,
                ));
            }
        }
        actions.child(self.command_button(CommandId::Flip, ButtonKind::Quiet, cx))
    }

    fn command_button(
        &self,
        id: CommandId,
        kind: ButtonKind,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = Language::current(cx);
        let entry = self.command_entry(id, language, cx);
        Button::new(format!("play-{}", command_slug(id)), entry.name, kind)
            .disabled(!entry.enabled)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.execute_command(id, window, cx);
            }))
            .render(cx)
    }
}

struct FailureTexts {
    heading: String,
    message: String,
    action: &'static str,
}

fn failure_box(theme: Theme, language: Language, texts: FailureTexts) -> Stateful<Div> {
    let aria = aria_label(language, &Problem::new(texts.message.clone(), texts.action));
    let FailureTexts {
        heading,
        message,
        action,
    } = texts;
    div()
        .id("play-engine-failure")
        .debug_selector(|| "play-engine-failure".to_owned())
        .role(Role::Alert)
        .aria_label(aria)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.danger)
        .bg(theme.palette.danger_surface)
        .child(
            div()
                .id("play-engine-failure-title")
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(heading.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.danger)
                .child(heading),
        )
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(message),
        )
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(action),
        )
}

fn side_name(game: &GameSnapshot, side: Color) -> String {
    match side {
        Color::White => game.white.name.clone(),
        Color::Black => game.black.name.clone(),
    }
}
