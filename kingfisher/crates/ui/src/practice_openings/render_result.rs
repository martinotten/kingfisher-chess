//! Final session result screen.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};

use super::render_feedback::totals_chips;
use super::{CommandId, PracticeOpeningsView};
use crate::apply_theme::{ButtonKind, Theme};
use crate::translate_text::{Language, tr};
use kingfisher_app::practice_openings::PracticeResult;

impl PracticeOpeningsView {
    pub(super) fn render_result(
        &self,
        result: &PracticeResult,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let practice = self.render_action_button(CommandId::Practice, ButtonKind::Primary, cx);
        let overview =
            self.render_action_button(CommandId::BackToOverview, ButtonKind::Secondary, cx);
        div()
            .id("practice-result")
            .debug_selector(|| "practice-result".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(theme.spacing.lg))
            .p(px(theme.spacing.lg))
            .w_full()
            .min_w_0()
            .overflow_y_scroll()
            .child(
                div()
                    .id("practice-result-heading")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(tr!(language, "practice.result.title"))
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "practice.result.title")),
            )
            .child(result_message(language, result, theme))
            .child(totals_chips(language, result.totals, theme))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(theme.spacing.sm))
                    .child(practice)
                    .child(overview),
            )
    }
}

fn result_message(language: Language, _result: &PracticeResult, theme: Theme) -> Stateful<Div> {
    div()
        .id("practice-result-message")
        .role(Role::Status)
        .aria_label(tr!(language, "practice.result.description"))
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(tr!(language, "practice.result.description"))
}
