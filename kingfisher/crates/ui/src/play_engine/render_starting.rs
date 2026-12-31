//! The starting screen while a game prepares engines or an opening book.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::PlayAction;

use super::PlayEngineView;
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr};

fn cancel_button(cx: &mut Context<PlayEngineView>) -> Stateful<Div> {
    let language = Language::current(cx);
    Button::new(
        "play-cancel-start",
        tr!(language, "play.starting.cancel"),
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(|view, _, _, cx| {
        view.send_action(&PlayAction::CancelStart, cx);
    }))
    .render(cx)
}

fn starting_card(theme: Theme, title: &'static str, message: &'static str) -> Stateful<Div> {
    div()
        .id("play-starting-card")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.md))
        .p(px(theme.spacing.lg))
        .rounded(px(theme.radius.md))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .child(
            div()
                .id("play-starting-title")
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title)
                .text_size(px(theme.text.lg))
                .text_color(theme.palette.text)
                .child(title),
        )
        .child(
            div()
                .id("play-starting-message")
                .role(Role::Label)
                .aria_label(message)
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(message),
        )
}

impl PlayEngineView {
    pub(super) fn render_starting(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = tr!(language, "play.starting.title");
        let message = tr!(language, "play.starting.message");
        let card = starting_card(theme, title, message).child(cancel_button(cx));
        div()
            .id("play-starting")
            .debug_selector(|| "play-starting".to_owned())
            .role(Role::Status)
            .aria_label(title)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.palette.background)
            .child(card)
    }
}
