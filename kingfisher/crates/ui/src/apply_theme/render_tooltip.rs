//! Hover tooltip around any child element.

use gpui::{
    AnyElement, App, Context, IntoElement, Render, Role, SharedString, Window, div, prelude::*, px,
};

use super::Theme;

type ChildBuilder = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// A wrapper that reveals a tooltip on hover and exposes it to assistive technology.
pub struct Tooltip {
    id: SharedString,
    label: SharedString,
    hovered: bool,
    build_child: Option<ChildBuilder>,
}

impl Tooltip {
    /// Creates an empty tooltip wrapper.
    pub fn new(
        _cx: &mut Context<Self>,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hovered: false,
            build_child: None,
        }
    }

    /// Sets the builder for the element the tooltip describes.
    pub fn child(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.build_child = Some(Box::new(build));
        self
    }

    /// Whether the tooltip is currently shown.
    pub fn is_shown(&self) -> bool {
        self.hovered
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let debug_id = self.id.to_string();
        let child = self.build_child.as_ref().map(|build| build(window, cx));
        let mut root = div()
            .id(self.id.clone())
            .debug_selector(move || debug_id)
            .aria_description(self.label.clone())
            .relative()
            .flex()
            .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                if this.hovered != *hovered {
                    this.hovered = *hovered;
                    cx.notify();
                }
            }))
            .children(child);
        if self.hovered {
            root = root.child(
                div()
                    .id((self.id.clone(), 0usize))
                    .role(Role::Tooltip)
                    .aria_label(self.label.clone())
                    .absolute()
                    .top(px(theme.spacing.xl))
                    .left(px(0.0))
                    .px(px(theme.spacing.sm))
                    .py(px(theme.spacing.xs))
                    .rounded(px(theme.radius.sm))
                    .border_1()
                    .border_color(theme.palette.border)
                    .bg(theme.palette.panel)
                    .text_color(theme.palette.text)
                    .text_size(px(theme.text.sm))
                    .child(self.label.clone()),
            );
        }
        root
    }
}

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
