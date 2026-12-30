//! Shared shell pieces of the review view: notices, state dispatch and action buttons.

use gpui::{Context, Window, div, prelude::*, px};
use kingfisher_app::review_game::ReviewStatus;

use super::translate_errors::error_problem;
use super::{CommandId, ReviewGameView};
use crate::apply_theme::{Button, ButtonKind, Theme, panel_header};
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};

impl ReviewGameView {
    pub(super) fn render_notices(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut notices = Vec::new();
        if let Some(error) = self.action_error.as_ref() {
            let language = Language::current(cx);
            let problem = error_problem(language, error);
            notices.push(
                render_notice(
                    cx,
                    Notice {
                        id: "review-action-error",
                        dismiss_id: "review-action-error-dismiss",
                        problem: &problem,
                    },
                    cx.listener(|view, _, _, cx| view.execute_command(CommandId::DismissError, cx)),
                )
                .into_any_element(),
            );
        }
        notices
    }

    pub(super) fn render_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(state) = self.state.clone() else {
            return div()
                .id("review-game-missing")
                .debug_selector(|| "review-game-missing".to_owned())
                .role(gpui::Role::Status)
                .aria_label(tr!(language, "review.empty.missing"))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_color(theme.palette.muted_text)
                        .child(tr!(language, "review.empty.missing")),
                )
                .into_any_element();
        };
        let body = match state.snapshot.status {
            ReviewStatus::Idle => self.render_start(&state, window, cx).into_any_element(),
            ReviewStatus::Running => self.render_running(&state, cx).into_any_element(),
            ReviewStatus::Finished => self.render_result(&state, cx).into_any_element(),
            ReviewStatus::Cancelled | ReviewStatus::Failed(_) => {
                self.render_stopped(&state, cx).into_any_element()
            }
        };
        div()
            .id("review-game-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .overflow_y_scroll()
            .p(px(theme.spacing.lg))
            .child(body)
            .into_any_element()
    }

    pub(super) fn render_panel_header(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        panel_header(cx, "review-game-title", tr!(language, "review.panel.title"))
    }

    pub(super) fn render_action_button(
        &self,
        id: CommandId,
        kind: ButtonKind,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let language = Language::current(cx);
        let entry = self.command_entry(id, language, cx);
        Button::new(format!("review-button-{id:?}"), entry.name, kind)
            .disabled(!entry.enabled)
            .on_click(cx.listener(move |view, _, _, cx| view.execute_command(id, cx)))
            .render(cx)
    }
}
