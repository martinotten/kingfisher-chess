//! The text box shown while the pointer rests on a control.

use gpui::{Context, IntoElement, Pixels, Render, Role, SharedString, Window, div, prelude::*, px};

use super::Theme;

/// Small text box shown in hover tooltips for shortcuts and hints.
pub(crate) struct TextTooltip {
    text: SharedString,
    left: Pixels,
    top: Pixels,
}

/// Clear of the pointer, so it does not hide what it explains.
const POINTER_SIZE: Pixels = px(18.0);

impl TextTooltip {
    pub(crate) fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            left: px(0.0),
            top: POINTER_SIZE,
        }
    }

    /// Shows the text to the right of `edge` instead of below the pointer.
    pub(crate) fn right_of(mut self, edge: Pixels, window: &Window) -> Self {
        self.left = (edge - window.mouse_position().x).max(px(0.0));
        self.top = px(0.0);
        self
    }
}

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let text = div()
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
            .child(self.text.clone());
        div().pl(self.left).pt(self.top).child(text)
    }
}
