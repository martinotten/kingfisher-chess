//! Confirmation dialogs over the game for resign, abort and draw offers.

use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::play_engine::PlayAction;

use super::ConfirmDialog;
use super::PlayEngineView;
use crate::apply_theme::{Button, ButtonKind, Theme, move_focus_inside};
use crate::translate_text::{Language, tr};

#[derive(Clone, Copy)]
struct DialogTexts {
    slug: &'static str,
    title: &'static str,
    message: &'static str,
    confirm: &'static str,
    cancel: &'static str,
}

fn texts(language: Language, dialog: ConfirmDialog) -> DialogTexts {
    match dialog {
        ConfirmDialog::Resign => DialogTexts {
            slug: "resign",
            title: tr!(language, "play.resign.title"),
            message: tr!(language, "play.resign.message"),
            confirm: tr!(language, "play.resign.confirm"),
            cancel: tr!(language, "play.resign.cancel"),
        },
        ConfirmDialog::Abort => DialogTexts {
            slug: "abort",
            title: tr!(language, "play.abort.title"),
            message: tr!(language, "play.abort.message"),
            confirm: tr!(language, "play.abort.confirm"),
            cancel: tr!(language, "play.abort.cancel"),
        },
        ConfirmDialog::DrawOffer => DialogTexts {
            slug: "draw",
            title: tr!(language, "play.draw.title"),
            message: tr!(language, "play.draw.message"),
            confirm: tr!(language, "play.draw.confirm"),
            cancel: tr!(language, "play.draw.cancel"),
        },
    }
}

impl PlayEngineView {
    pub(super) fn open_dialog(
        &mut self,
        dialog: ConfirmDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog == Some(dialog) {
            return;
        }
        self.dialog = Some(dialog);
        window.focus(&self.confirm_cancel_focus, cx);
        cx.notify();
    }

    pub(super) fn cancel_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            return;
        }
        self.dialog = None;
        self.focus_board(window, cx);
        cx.notify();
    }

    pub(super) fn confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let action = match dialog {
            ConfirmDialog::Resign => PlayAction::Resign,
            ConfirmDialog::Abort => PlayAction::Abort,
            ConfirmDialog::DrawOffer => PlayAction::OfferDraw,
        };
        self.send_action(&action, cx);
        self.focus_board(window, cx);
        cx.notify();
    }

    pub(super) fn render_resign(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let dialog = self.dialog?;
        let theme = Theme::current(cx);
        let texts = texts(Language::current(cx), dialog);
        let overlay_id = format!("play-{}-overlay", texts.slug);
        Some(
            div()
                .id(overlay_id.clone())
                .debug_selector(move || overlay_id)
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(theme.spacing.xl))
                .bg(theme.palette.background.opacity(0.75))
                .child(self.render_confirm_dialog(texts, cx)),
        )
    }

    fn render_confirm_dialog(&self, texts: DialogTexts, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let slug = texts.slug;
        let dialog_id = format!("play-{slug}-dialog");
        let title_id = format!("play-{slug}-title");
        let message_id = format!("play-{slug}-message");
        div()
            .id(dialog_id.clone())
            .debug_selector(move || dialog_id)
            .role(Role::Dialog)
            .aria_label(texts.title)
            .track_focus(&self.confirm_focus)
            .on_key_down(cx.listener(|view, event, window, cx| {
                move_focus_inside(&view.confirm_focus, event, window, cx);
            }))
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
                    .id(title_id.clone())
                    .debug_selector(move || title_id)
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(texts.title)
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(texts.title),
            )
            .child(
                div()
                    .id(message_id.clone())
                    .debug_selector(move || message_id)
                    .role(Role::Alert)
                    .aria_label(texts.message)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(texts.message),
            )
            .child(self.render_confirm_buttons(texts, cx))
    }

    fn render_confirm_buttons(&self, texts: DialogTexts, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let slug = texts.slug;
        let cancel_id = format!("play-{slug}-cancel");
        let confirm_id = format!("play-{slug}-confirm");
        let cancel = Button::new(cancel_id, texts.cancel, ButtonKind::Secondary)
            .track_focus(self.confirm_cancel_focus.clone())
            .on_click(cx.listener(|view, _, window, cx| view.cancel_dialog(window, cx)))
            .render(cx);
        let confirm = Button::new(confirm_id, texts.confirm, ButtonKind::Danger)
            .track_focus(self.confirm_ok_focus.clone())
            .on_click(cx.listener(|view, _, window, cx| view.confirm_dialog(window, cx)))
            .render(cx);
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(theme.spacing.sm))
            .child(cancel)
            .child(confirm)
    }
}
