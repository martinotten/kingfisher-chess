//! Text, button and dialog building blocks shared by the Databases pages.

use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::button;
use gpui::{ClickEvent, Context, Div, Stateful, Window, div, prelude::*, px};

/// Small dimmed text used for hints, paths and captions.
pub(super) fn dimmed_text(content: impl IntoElement) -> Div {
    div()
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(theme::dimmed())
        .child(content)
}

/// Medium-weight heading above a group of controls.
pub(super) fn subheading(label: &'static str) -> Div {
    div()
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .font_weight(theme::WEIGHT_MEDIUM)
        .child(t(label))
}

/// Dimmed message in the middle of an otherwise empty pane.
pub(super) fn centered_message(message: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(theme::dimmed())
        .child(message)
}

/// Click listener that returns the keyboard focus to the workspace before it
/// runs `action`, so that shortcuts keep working after a click.
pub(super) fn focused(
    action: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static,
) -> impl Fn(&mut Workspace, &ClickEvent, &mut Window, &mut Context<Workspace>) + 'static {
    move |view, _, window, cx| {
        view.focus.focus(window, cx);
        action(view, cx);
    }
}

/// A button with a [`focused`] click listener.
pub(super) fn action_button(
    label: &'static str,
    selector: &'static str,
    cx: &mut Context<Workspace>,
    action: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static,
) -> Stateful<Div> {
    button(label)
        .debug_selector(move || selector.into())
        .on_click(cx.listener(focused(action)))
}

/// [`action_button`] in the red style of destructive actions.
pub(super) fn danger_action_button(
    label: &'static str,
    selector: &'static str,
    cx: &mut Context<Workspace>,
    action: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static,
) -> Stateful<Div> {
    action_button(label, selector, cx, action)
        .text_color(theme::danger())
        .border_color(theme::danger().opacity(0.6))
}

/// Dims the page behind `card`. `id` is also the debug selector.
pub(super) fn dialog_overlay(id: &'static str, card: Div) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(theme::dim_black())
        .child(card)
}

/// Title, question and affected file of a dialog that confirms a deletion.
pub(super) fn delete_dialog_card(
    width: f32,
    title: &'static str,
    question: String,
    file: String,
) -> Div {
    crate::ui::dialog_card(width)
        .gap(px(theme::SPACE_SM))
        .p(px(theme::SPACE_LG))
        .child(dialog_title(title).text_color(theme::text_bright()))
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::text())
                .child(question),
        )
        .child(dimmed_text(file))
}

pub(super) fn dialog_title(label: &'static str) -> Div {
    div()
        .text_size(px(theme::scaled_font(theme::FONT_LG)))
        .font_weight(theme::WEIGHT_BOLD)
        .child(t(label))
}

/// Makes `element` findable in tests by an id that is only known at runtime.
pub(super) fn with_selector(element: Stateful<Div>, id: String) -> Stateful<Div> {
    element.debug_selector(|| id)
}
