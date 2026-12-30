//! Empty state with optional action.

use gpui::{AnyElement, App, Div, IntoElement, Role, SharedString, Stateful, div, prelude::*, px};

use super::Theme;

/// A centered explanation shown when a view has no content.
pub struct EmptyState {
    id: SharedString,
    title: SharedString,
    description: SharedString,
    action: Option<AnyElement>,
}

impl EmptyState {
    /// Creates an empty state.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            action: None,
        }
    }

    /// Adds an action below the description.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// Renders the empty state using the current global theme.
    pub fn render(self, cx: &App) -> Stateful<Div> {
        let theme = Theme::current(cx);
        div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title.clone())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(theme.spacing.md))
            .p(px(theme.spacing.xl))
            .text_center()
            .child(
                div()
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(self.title),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(self.description),
            )
            .children(self.action)
    }
}
