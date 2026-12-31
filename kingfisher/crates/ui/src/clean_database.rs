//! Telling what cleaning up a database did or why it failed.

#[cfg(test)]
mod tests;

mod translate_errors;

use gpui::{AnyElement, App, ClickEvent, Role, Window, div, prelude::*, px};
use kingfisher_app::clean_database::{CleanDatabaseError, CleanDatabaseState, CleanReport};

pub(crate) use self::translate_errors::error_problem;
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, format_bytes, tr, tr_args, tr_plural};

/// Shows the running cleaning with a button to stop it, or how the last one ended.
///
/// `on_end` stops the running cleaning or dismisses its result, whichever is shown.
pub(crate) fn render_cleaning(
    state: &CleanDatabaseState,
    on_end: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    let language = Language::current(cx);
    if let Some(database) = state.database() {
        let title = database.file_stem().unwrap_or_default().to_string_lossy();
        let text = tr_args!(language, "clean.running", "title" => title);
        let stop = Button::new(
            "clean-cancel",
            tr!(language, "common.cancel"),
            ButtonKind::Secondary,
        );
        return Some(status_line(
            "clean-running",
            text,
            stop.on_click(on_end),
            cx,
        ));
    }
    Some(match state.result()? {
        Ok(report) => {
            let text = report_text(language, report);
            let dismiss = Button::new(
                "clean-dismiss",
                tr!(language, "common.dismiss"),
                ButtonKind::Quiet,
            );
            status_line("clean-done", text, dismiss.on_click(on_end), cx)
        }
        Err(error) => failure_notice(language, error, on_end, cx),
    })
}

fn failure_notice(
    language: Language,
    error: &CleanDatabaseError,
    on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let notice = Notice {
        id: "clean-error",
        dismiss_id: "clean-dismiss",
        problem: &error_problem(language, error),
    };
    render_notice(cx, notice, on_dismiss).into_any_element()
}

fn report_text(language: Language, report: &CleanReport) -> String {
    if report.bytes_after >= report.bytes_before {
        return tr_plural!(
            language,
            "clean.done_same.one",
            "clean.done_same.other",
            report.empty_games
        );
    }
    tr_plural!(
        language,
        "clean.done.one",
        "clean.done.other",
        report.empty_games
    )
    .replace("{before}", &format_bytes(language, report.bytes_before))
    .replace("{after}", &format_bytes(language, report.bytes_after))
}

fn status_line(id: &'static str, text: String, button: Button, cx: &App) -> AnyElement {
    let theme = Theme::current(cx);
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .role(Role::Status)
        .aria_label(text.clone())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(div().min_w_0().child(text))
        .child(div().flex_none().child(button.render(cx)))
        .into_any_element()
}
