//! Running, cancelled and failed review states.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::review_game::{PartialReview, ReviewProgress, ReviewStatus};

use super::read_state::ReviewGameState;
use super::render_rating::rating_cards;
use super::translate_errors::failure_problem;
use super::{CommandId, ReviewGameView};
use crate::apply_theme::{ButtonKind, Theme, panel_header, progress_bar};
use crate::report_problem::problem_box;
use crate::translate_text::{Language, format_integer, tr, tr_args, tr_plural};

impl ReviewGameView {
    pub(super) fn render_running(
        &mut self,
        state: &ReviewGameState,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let progress = progress_text(language, state.snapshot.progress);
        let fraction = progress_fraction(state.snapshot.progress);
        let bar = progress_bar(cx, "review-progress", progress, fraction);
        let cancel = self.render_action_button(CommandId::Cancel, ButtonKind::Secondary, cx);
        let partial = self.render_partial(&state.snapshot.partial, language, theme);
        div()
            .id("review-running")
            .debug_selector(|| "review-running".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w_full()
            .min_w_0()
            .child(panel_header(
                cx,
                "review-running-title",
                tr!(language, "review.running.title"),
            ))
            .child(bar)
            .child(div().flex().flex_row().flex_wrap().child(cancel))
            .child(partial)
    }

    pub(super) fn render_stopped(
        &mut self,
        state: &ReviewGameState,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = match state.snapshot.status {
            ReviewStatus::Cancelled => tr!(language, "review.cancelled.title"),
            _ => tr!(language, "review.failed.title"),
        };
        let mut root = div()
            .id("review-stopped")
            .debug_selector(|| "review-stopped".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w_full()
            .min_w_0()
            .child(panel_header(cx, "review-stopped-title", title));
        if let Some(failure) = state.snapshot.failure() {
            let problem = failure_problem(language, failure);
            root = root.child(problem_box(cx, "review-failure-panel", &problem));
        } else {
            root = root.child(
                div()
                    .id("review-cancelled-message")
                    .debug_selector(|| "review-cancelled-message".to_owned())
                    .role(Role::Status)
                    .aria_label(tr!(language, "review.cancelled.message"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "review.cancelled.message")),
            );
        }
        let partial = &state.snapshot.partial;
        root.child(self.render_stopped_actions(cx))
            .when(!partial.moves.is_empty(), |root| {
                root.child(self.render_partial(partial, language, theme))
            })
    }

    fn render_stopped_actions(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let resume = self.render_action_button(CommandId::Resume, ButtonKind::Primary, cx);
        let start = self.render_action_button(CommandId::NewReport, ButtonKind::Secondary, cx);
        div()
            .id("review-stopped-actions")
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(theme.spacing.sm))
            .child(resume)
            .child(start)
    }

    pub(super) fn render_partial(
        &self,
        partial: &PartialReview,
        language: Language,
        theme: Theme,
    ) -> Stateful<Div> {
        let mut section = div()
            .id("review-partial")
            .debug_selector(|| "review-partial".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("review-partial-heading")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(tr!(language, "review.partial.title"))
                    .text_size(px(theme.text.md))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "review.partial.title")),
            );
        if partial.moves.is_empty() {
            return section.child(
                div()
                    .id("review-partial-waiting")
                    .role(Role::Status)
                    .aria_label(tr!(language, "review.partial.waiting"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "review.partial.waiting")),
            );
        }
        section = section.child(rating_cards(&partial.rating, language, theme));
        let count = partial.moves.len();
        let moves = tr_plural!(
            language,
            "review.partial.moves.one",
            "review.partial.moves.other",
            count as u64
        );
        section.child(
            div()
                .id("review-partial-moves")
                .debug_selector(|| "review-partial-moves".to_owned())
                .role(Role::Status)
                .aria_label(moves.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(moves),
        )
    }
}

/// A short line read out when it appears.
pub(super) fn status_text(
    id: &'static str,
    text: &'static str,
    color: gpui::Rgba,
    theme: Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .role(Role::Status)
        .aria_label(text)
        .text_size(px(theme.text.sm))
        .text_color(color)
        .child(text)
}

fn progress_text(language: Language, progress: ReviewProgress) -> String {
    tr_args!(
        language,
        "review.progress.label",
        "completed" => format_integer(language, progress.completed as i64),
        "total" => format_integer(language, progress.total as i64)
    )
}

pub(super) fn progress_fraction(progress: ReviewProgress) -> f32 {
    if progress.total == 0 {
        return 1.0;
    }
    progress.completed as f32 / progress.total as f32
}
