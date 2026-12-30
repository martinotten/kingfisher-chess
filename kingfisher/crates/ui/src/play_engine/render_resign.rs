//! The resign confirmation dialog over the game.

use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::play_engine::PlayScreen;

use super::PlayEngineView;
use super::connect_play::PlayAction;
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr};

impl PlayEngineView {
    pub(super) fn open_resign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.resign_dialog {
            return;
        }
        self.resign_dialog = true;
        window.focus(&self.resign_cancel_focus, cx);
        cx.notify();
    }

    pub(super) fn cancel_resign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.resign_dialog {
            return;
        }
        self.resign_dialog = false;
        self.focus_board(window, cx);
        cx.notify();
    }

    pub(super) fn confirm_resign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.resign_dialog {
            return;
        }
        self.resign_dialog = false;
        let side = self.snapshot.as_ref().and_then(|snapshot| {
            let PlayScreen::Game(game) = &snapshot.screen else {
                return None;
            };
            game.resign_side
        });
        if let Some(side) = side {
            self.send_action(PlayAction::Resign(side), cx);
        }
        self.focus_board(window, cx);
        cx.notify();
    }

    pub(super) fn render_resign(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.resign_dialog {
            return None;
        }
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = tr!(language, "play.resign.title");
        let cancel = Button::new(
            "play-resign-cancel",
            tr!(language, "play.resign.cancel"),
            ButtonKind::Secondary,
        )
        .track_focus(self.resign_cancel_focus.clone())
        .on_click(cx.listener(|view, _, window, cx| view.cancel_resign(window, cx)))
        .render(cx);
        let confirm = Button::new(
            "play-resign-confirm",
            tr!(language, "play.resign.confirm"),
            ButtonKind::Danger,
        )
        .track_focus(self.resign_confirm_focus.clone())
        .on_click(cx.listener(|view, _, window, cx| view.confirm_resign(window, cx)))
        .render(cx);
        Some(
            div()
                .id("play-resign-overlay")
                .debug_selector(|| "play-resign-overlay".to_owned())
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(theme.spacing.xl))
                .bg(theme.palette.background.opacity(0.75))
                .child(
                    div()
                        .id("play-resign-dialog")
                        .debug_selector(|| "play-resign-dialog".to_owned())
                        .role(Role::Dialog)
                        .aria_label(title)
                        .flex()
                        .flex_col()
                        .gap(px(theme.spacing.md))
                        .w(px(360.0))
                        .max_w_full()
                        .p(px(theme.spacing.lg))
                        .rounded(px(theme.radius.md))
                        .border_1()
                        .border_color(theme.palette.border)
                        .bg(theme.palette.panel)
                        .child(
                            div()
                                .id("play-resign-title")
                                .role(Role::Heading)
                                .aria_level(2)
                                .aria_label(title)
                                .text_size(px(theme.text.lg))
                                .text_color(theme.palette.text)
                                .child(title),
                        )
                        .child(
                            div()
                                .id("play-resign-message")
                                .role(Role::Alert)
                                .aria_label(tr!(language, "play.resign.message"))
                                .text_size(px(theme.text.sm))
                                .text_color(theme.palette.text)
                                .child(tr!(language, "play.resign.message")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_end()
                                .gap(px(theme.spacing.sm))
                                .child(cancel)
                                .child(confirm),
                        ),
                ),
        )
    }
}
