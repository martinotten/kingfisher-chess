//! Every failure says what happened and what to do next.
//!
//! Flows translate their own errors into a [`Problem`] and share the notice
//! box and its dismiss control here.

mod translate_causes;
mod translate_requests;

use gpui::{App, ClickEvent, Div, Role, SharedString, Stateful, Window, div, prelude::*, px};

pub(crate) use self::translate_causes::{is_disk_full, storage_cause};
pub(crate) use self::translate_requests::request_problem;
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr, tr_args};

/// A translated failure message with one concrete next step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What went wrong.
    pub message: String,
    /// What the user can do next.
    pub action: &'static str,
}

impl Problem {
    /// Creates a problem from its translated message and next step.
    pub fn new(message: impl Into<String>, action: &'static str) -> Self {
        Self {
            message: message.into(),
            action,
        }
    }
}

/// Accessible text combining a failure message and its next step.
pub fn aria_label(language: Language, problem: &Problem) -> String {
    let message = problem.message.clone();
    let action = problem.action;
    tr_args!(
        language,
        "problem.aria",
        "message" => message,
        "action" => action
    )
}

/// The visual context of a problem notice.
#[derive(Clone, Copy)]
pub struct Notice<'a> {
    /// Element id of the notice box.
    pub id: &'static str,
    /// Element id of the dismiss button.
    pub dismiss_id: &'static str,
    /// The translated failure to show.
    pub problem: &'a Problem,
}

/// Renders a problem with its message, next step and dismiss button.
pub fn render_notice(
    cx: &App,
    notice: Notice<'_>,
    on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let language = Language::current(cx);
    let aria = aria_label(language, notice.problem);
    let dismiss = Button::new(
        SharedString::from(notice.dismiss_id),
        tr!(language, "common.dismiss"),
        ButtonKind::Quiet,
    )
    .on_click(on_dismiss)
    .render(cx);
    div()
        .id(notice.id)
        .debug_selector(move || notice.id.to_owned())
        .role(Role::Alert)
        .aria_label(aria)
        .flex()
        .items_start()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.danger)
        .bg(theme.palette.danger_surface)
        .child(problem_body(notice.problem, theme))
        .child(dismiss)
}

fn problem_body(problem: &Problem, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w_0()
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

/// Renders a problem message and its next step without a dismiss button.
pub fn problem_box(cx: &App, id: impl Into<SharedString>, problem: &Problem) -> Stateful<Div> {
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
