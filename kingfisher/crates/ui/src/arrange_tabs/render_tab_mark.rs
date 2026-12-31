//! Unsaved and file-issue marks that stay visible outside the truncated title.

use gpui::{
    Context, IntoElement, Render, Role, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::TabBarItem;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

struct TabMarkTooltip {
    text: SharedString,
}

impl Render for TabMarkTooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        div()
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

pub(super) fn tab_mark(
    item: &TabBarItem,
    language: Language,
    theme: Theme,
) -> Option<Stateful<gpui::Div>> {
    let (symbol, label, tooltip, color) = if item.issue {
        (
            tr!(language, "tabs.issue_mark"),
            tr!(language, "tabs.mark.file_issue"),
            tr!(language, "tabs.mark.file_issue.tooltip"),
            theme.palette.danger,
        )
    } else if item.unsaved {
        (
            tr!(language, "tabs.unsaved_mark"),
            tr!(language, "tabs.mark.unsaved"),
            tr!(language, "tabs.mark.unsaved.tooltip"),
            theme.palette.accent_foreground,
        )
    } else {
        return None;
    };
    let debug_id = format!("tab-mark-{}", item.id);
    let tooltip_text = SharedString::from(tooltip.to_owned());
    Some(
        div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .flex_none()
            .role(Role::Status)
            .aria_label(label.to_owned())
            .aria_description(tooltip.to_owned())
            .text_color(color)
            .child(symbol)
            .tooltip(move |_window, cx| {
                cx.new(|_| TabMarkTooltip {
                    text: tooltip_text.clone(),
                })
                .into()
            }),
    )
}
