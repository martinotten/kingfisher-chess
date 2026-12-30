//! A persistent problem notice with a concrete next step.

use gpui::{App, Div, Role, SharedString, Stateful, div, prelude::*, px};

use crate::apply_theme::Theme;
use crate::report_problem::{Problem, aria_label};
use crate::translate_text::Language;

/// Renders a problem message and its next step without a dismiss button.
pub(super) fn problem_box(
    cx: &App,
    id: impl Into<SharedString>,
    problem: &Problem,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let language = Language::current(cx);
    let id = id.into();
    let debug_id = id.clone();
    div()
        .id(id)
        .debug_selector(move || debug_id.to_string())
        .role(Role::Alert)
        .aria_label(aria_label(language, problem))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.danger)
        .bg(theme.palette.danger_surface)
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.danger)
                .child(problem.message.clone()),
        )
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.text)
                .child(problem.action),
        )
}
