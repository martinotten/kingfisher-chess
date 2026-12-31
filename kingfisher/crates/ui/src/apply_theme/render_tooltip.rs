//! The text box shown while the pointer rests on a control.

use gpui::{Context, IntoElement, Render, Role, SharedString, Window, div, prelude::*, px};

use super::Theme;

/// Small text box shown in hover tooltips for shortcuts and hints.
pub(crate) struct TextTooltip {
    text: SharedString,
}

impl TextTooltip {
    pub(crate) fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        div()
            .id("text-tooltip")
            .debug_selector(|| "text-tooltip".to_owned())
            .role(Role::Tooltip)
            .aria_label(self.text.clone())
            .px(px(theme.spacing.sm))
            .py(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.text)
            .child(self.text.clone())
    }
}
