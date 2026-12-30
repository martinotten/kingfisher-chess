use std::time::Duration;

use gpui::{Context, Entity, div, prelude::*, px};

use crate::apply_theme::Theme;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, format_integer, format_number, tr_args};

use super::ManageDatabasesView;

pub(super) fn field_wrapper(
    theme: Theme,
    label: &'static str,
    input: Entity<TextInputView>,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w(px(140.0))
        .flex_1()
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(input)
}

pub(super) fn set_text(
    entity: &Entity<TextInputView>,
    text: &str,
    cx: &mut Context<ManageDatabasesView>,
) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}

pub(super) fn format_bytes(language: Language, bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if mib >= 1.0 {
        tr_args!(
            language,
            "manage.size.mib",
            "value" => format_number(language, mib, 1)
        )
    } else {
        let kib = (bytes as f64 / 1024.0).max(0.0);
        tr_args!(
            language,
            "manage.size.kib",
            "value" => format_number(language, kib, 1)
        )
    }
}

pub(super) fn format_duration(language: Language, duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 60 {
        let minutes = seconds / 60;
        let rest = seconds % 60;
        tr_args!(
            language,
            "manage.time.minutes",
            "minutes" => format_integer(language, minutes.min(i64::MAX as u64) as i64),
            "seconds" => format_integer(language, rest.min(i64::MAX as u64) as i64)
        )
    } else {
        tr_args!(
            language,
            "manage.time.seconds",
            "seconds" => format_integer(language, seconds.min(i64::MAX as u64) as i64)
        )
    }
}
