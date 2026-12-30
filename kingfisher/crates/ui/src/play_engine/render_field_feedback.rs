//! Setup field problems and start failures shown under their field.

use gpui::{Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{SetupError, SetupField, StartFailure};

use super::render_setup::SetupState;
use super::translate_errors::{setup_failure_text, setup_problem_text};
use crate::apply_theme::Theme;
use crate::translate_text::Language;

/// Shows setup problems and a start failure under their field.
pub(super) fn field_feedback(
    language: Language,
    theme: Theme,
    field: SetupField,
    state: &SetupState<'_>,
) -> Div {
    let mut area = div().flex().flex_col().gap(px(theme.spacing.xs));
    if let Some(error) = state.problems.iter().find(|error| error.field == field) {
        area = area.child(field_error(language, theme, field, error));
    }
    if let Some(failure) = state.failure.filter(|failure| failure.field == field) {
        area = area.child(failure_error(language, theme, field, failure));
    }
    area
}

pub(super) fn field_error(
    language: Language,
    theme: Theme,
    field: SetupField,
    error: &SetupError,
) -> Stateful<Div> {
    let text = setup_problem_text(language, &error.problem);
    field_alert(theme, format!("play-error-{}", field_slug(field)), text)
}

fn failure_error(
    language: Language,
    theme: Theme,
    field: SetupField,
    failure: &StartFailure,
) -> Stateful<Div> {
    let text = setup_failure_text(language, &failure.reason);
    field_alert(theme, format!("play-failure-{}", field_slug(field)), text)
}

fn field_alert(theme: Theme, id: String, text: String) -> Stateful<Div> {
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .role(Role::Alert)
        .aria_label(text.clone())
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.danger)
        .child(text)
}

pub(super) fn field_slug(field: SetupField) -> &'static str {
    match field {
        SetupField::FirstPlayer => "first-player",
        SetupField::SecondPlayer => "second-player",
        SetupField::FirstClock => "first-clock",
        SetupField::SecondClock => "second-clock",
        SetupField::StartPosition => "start-position",
        SetupField::OpeningBook => "opening-book",
        SetupField::Date => "date",
    }
}
