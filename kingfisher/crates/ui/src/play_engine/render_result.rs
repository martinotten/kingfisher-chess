//! What stopped the game: its result or a failed engine, with the next steps.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{EngineFailure, GameResult};

use super::PlayEngineView;
use super::build_commands::CommandId;
use super::translate_errors::engine_failure_text;
use super::translate_results::{result_outcome_text, result_reason_text};
use crate::apply_theme::{ButtonKind, Theme};
use crate::report_problem::{Problem, aria_label};
use crate::translate_text::{Language, tr, tr_args};

impl PlayEngineView {
    pub(super) fn render_failure(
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

    pub(super) fn render_result(
        &self,
        result: GameResult,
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
