//! Opening name at the head of the move list.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_domain::name_opening::OpeningName;

use crate::apply_theme::Theme;
use crate::edit_game::EditGameView;

const OPENING_ROW_HEIGHT: f32 = 20.0;

pub(super) fn opening_label(opening: &OpeningName) -> Option<String> {
    opening.eco.map(|eco| format!("{eco} {}", opening.name))
}

pub(super) fn render_opening(
    theme: Theme,
    opening: Option<OpeningName>,
    hovered: bool,
    cx: &mut Context<EditGameView>,
) -> Stateful<Div> {
    let slot = div()
        .id("edit-notation-opening")
        .debug_selector(|| "edit-notation-opening".to_owned())
        .flex()
        .items_center()
        .w_full()
        .min_w(px(0.0))
        .h(px(OPENING_ROW_HEIGHT))
        .flex_none();
    let Some(full) = opening.as_ref().and_then(opening_label) else {
        return slot;
    };
    slot.child(opening_content(theme, full, hovered, cx))
}

fn opening_content(
    theme: Theme,
    full: String,
    hovered: bool,
    cx: &mut Context<EditGameView>,
) -> Stateful<Div> {
    let mut content = div()
        .id("edit-opening-wrap")
        .relative()
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .on_hover(cx.listener(move |view, hovered: &bool, _window, cx| {
            if view.opening_hovered != *hovered {
                view.opening_hovered = *hovered;
                cx.notify();
            }
        }))
        .child(
            div()
                .id("edit-opening-text")
                .debug_selector(|| "edit-opening-text".to_owned())
                .role(Role::Label)
                .aria_label(full.clone())
                .aria_description(full.clone())
                .min_w(px(0.0))
                .flex_1()
                .truncate()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(full.clone()),
        );
    if hovered {
        content = content.child(opening_tooltip(theme, full));
    }
    content
}

fn opening_tooltip(theme: Theme, full: String) -> Stateful<Div> {
    div()
        .id("edit-opening-tooltip")
        .debug_selector(|| "edit-opening-tooltip".to_owned())
        .role(Role::Tooltip)
        .aria_label(full.clone())
        .absolute()
        .top(px(OPENING_ROW_HEIGHT))
        .left(px(0.0))
        .px(px(theme.spacing.sm))
        .py(px(theme.spacing.xs))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.text)
        .child(SharedString::from(full))
}
