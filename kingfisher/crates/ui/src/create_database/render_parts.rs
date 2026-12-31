//! Field and status pieces of the create-database form.

use gpui::{Entity, Role, Stateful, div, prelude::*, px};
use kingfisher_app::create_database::{CreateDatabaseError, CreatedDatabase};

use crate::apply_theme::Theme;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr, tr_args};

pub(super) fn field_box(
    theme: Theme,
    label: String,
    input: Entity<TextInputView>,
    id: &'static str,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .child(input),
        )
}

pub(super) fn file_field(
    language: Language,
    theme: Theme,
    input: Entity<TextInputView>,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(tr!(language, "manage.create.path")),
        )
        .child(
            div()
                .id("manage-create-path-field")
                .debug_selector(|| "manage-create-path-field".to_owned())
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.xs))
                .w_full()
                .min_w_0()
                .child(div().flex_1().min_w_0().child(input))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.muted_text)
                        .child(".duckdb"),
                ),
        )
}

pub(super) fn created_result(
    language: Language,
    created: &CreatedDatabase,
    theme: Theme,
) -> Stateful<gpui::Div> {
    div()
        .id("manage-create-result")
        .debug_selector(|| "manage-create-result".to_owned())
        .role(Role::Status)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.success)
        .child(tr_args!(
            language,
            "manage.create.done",
            "path" => created.path.to_string_lossy().to_string()
        ))
}

pub(super) fn create_error(
    language: Language,
    error: &CreateDatabaseError,
    theme: Theme,
) -> Stateful<gpui::Div> {
    let problem = super::translate_errors::error_problem(language, error);
    div()
        .id("manage-create-error")
        .debug_selector(|| "manage-create-error".to_owned())
        .role(Role::Alert)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.danger)
        .child(problem.message)
        .child(problem.action)
}
