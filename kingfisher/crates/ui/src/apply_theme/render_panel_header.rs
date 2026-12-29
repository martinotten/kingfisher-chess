//! Panel header.

use gpui::{App, Div, Role, SharedString, Stateful, div, prelude::*, px};

use super::Theme;

/// Renders a panel header with a heading role and level.
pub fn panel_header(
    cx: &App,
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let title = title.into();
    div()
        .id(id.into())
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title.clone())
        .pb(px(theme.spacing.sm))
        .text_size(px(theme.text.lg))
        .text_color(theme.palette.text)
        .child(title)
}
