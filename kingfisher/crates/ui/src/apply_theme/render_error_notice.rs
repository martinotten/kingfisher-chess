//! Error notice with an optional dismiss button.

use std::rc::Rc;

use gpui::{App, Div, Role, SharedString, Stateful, Window, div, prelude::*, px};

use super::render_button::Button;
use super::{Icon, Theme};
use crate::translate_text::Language;

/// The callback run when the notice is dismissed.
pub type DismissHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Renders an error notice.
pub fn error_notice(
    cx: &App,
    id: impl Into<SharedString>,
    message: impl Into<SharedString>,
    on_dismiss: Option<DismissHandler>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let language = Language::current(cx);
    let id: SharedString = id.into();
    let message = message.into();
    let mut root = div()
        .id(id.clone())
        .role(Role::Alert)
        .aria_label(message.clone())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .min_h(px(super::render_control::MIN_HIT_SIZE))
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.danger)
        .bg(theme.palette.danger_surface)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme.spacing.sm))
                .child(
                    div()
                        .text_color(theme.palette.danger)
                        .text_size(px(theme.text.md))
                        .child("!"),
                )
                .child(
                    div()
                        .text_color(theme.palette.text)
                        .text_size(px(theme.text.md))
                        .child(message),
                ),
        );
    if let Some(handler) = on_dismiss {
        let dismiss = crate::translate_text::tr!(language, "common.dismiss");
        root = root.child(
            Button::icon(format!("{}-dismiss", id), Icon::Close, dismiss)
                .on_click(move |_, window, cx| handler(window, cx))
                .render(cx),
        );
    }
    root
}
