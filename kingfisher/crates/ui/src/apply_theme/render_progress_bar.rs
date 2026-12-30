//! Progress bar.

use gpui::{App, Div, Role, SharedString, Stateful, div, prelude::*, px, relative};

use super::Theme;

/// Renders a progress bar for a fraction between 0.0 and 1.0.
pub fn progress_bar(
    cx: &App,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    fraction: f32,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let label: SharedString = label.into();
    let clamped = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let percent = (clamped * 100.0).round();
    div()
        .id(id.into())
        .role(Role::ProgressIndicator)
        .aria_label(label.clone())
        .aria_numeric_value(f64::from(percent))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(100.0)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(
            div()
                .w_full()
                .h(px(8.0))
                .rounded(px(theme.radius.full))
                .bg(theme.palette.panel_hover)
                .border_1()
                .border_color(theme.palette.border)
                .child(
                    div()
                        .h_full()
                        .w(relative(clamped))
                        .rounded(px(theme.radius.full))
                        .bg(theme.palette.accent),
                ),
        )
}
