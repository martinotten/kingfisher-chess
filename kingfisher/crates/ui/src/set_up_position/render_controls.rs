//! The setup editor controls: palette, fields, validation and actions.

use gpui::{App, Context, Entity, FontWeight, Role, Stateful, div, prelude::*, px};
use kingfisher_app::set_up_position::{SetupAction, SetupSnapshot};

use super::SetupPositionView;
use super::translate_setup::{fen_error_text, issue_text};
use crate::apply_theme::{Button, ButtonKind, Theme, move_focus_inside};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

struct LabeledInput {
    id: &'static str,
    label: &'static str,
    error: Option<String>,
}

impl SetupPositionView {
    pub(super) fn render_controls(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let palette = self.render_palette(snapshot, cx);
        let side = self.render_side_to_move(snapshot, cx);
        let castling = self.render_castling(snapshot, cx);
        let ep = self.render_en_passant(snapshot, cx);
        let fields = self.render_fields(cx);
        let fen = self.render_fen_section(snapshot, cx);
        let status = self.render_status(snapshot, cx);
        let actions = self.render_actions(snapshot, cx);
        div()
            .id("setup-controls-inner")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w_full()
            .min_w(px(0.0))
            .child(palette)
            .child(side)
            .child(castling)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .child(ep)
                    .children(fields),
            )
            .child(fen)
            .child(status)
            .child(actions)
    }

    fn render_fields(&self, cx: &mut Context<Self>) -> Vec<Stateful<gpui::Div>> {
        let language = Language::current(cx);
        let halfmove = LabeledInput {
            id: "setup-halfmove",
            label: tr!(language, "setup.halfmove.label"),
            error: None,
        };
        let fullmove = LabeledInput {
            id: "setup-fullmove",
            label: tr!(language, "setup.fullmove.label"),
            error: None,
        };
        vec![
            labeled_input(halfmove, self.inputs.halfmove.clone(), cx),
            labeled_input(fullmove, self.inputs.fullmove.clone(), cx),
        ]
    }

    fn render_fen_section(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let error = snapshot
            .fen_error
            .as_ref()
            .map(|error| fen_error_text(language, error));
        let spec = LabeledInput {
            id: "setup-fen",
            label: tr!(language, "setup.fen.label"),
            error,
        };
        let field = labeled_input(spec, self.inputs.fen.clone(), cx);
        div()
            .id("setup-fen-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w(px(0.0))
            .child(self.opening.clone())
            .child(field)
    }

    fn render_status(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let text = if let Some(error) = &snapshot.fen_error {
            fen_error_text(language, error)
        } else if snapshot.issues.is_empty() {
            tr!(language, "setup.valid").to_owned()
        } else {
            snapshot
                .issues
                .iter()
                .map(|issue| issue_text(language, issue))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let valid = snapshot.fen_error.is_none() && snapshot.issues.is_empty();
        div()
            .id("setup-status")
            .debug_selector(|| "setup-status".to_owned())
            .role(if valid { Role::Status } else { Role::Alert })
            .aria_label(text.clone())
            .text_size(px(theme.text.sm))
            .text_color(if valid {
                theme.palette.success
            } else {
                theme.palette.danger
            })
            .child(text)
    }

    fn render_actions(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let edit = self.render_edit_actions(cx);
        let decision = self.render_decision_actions(snapshot, cx);
        div()
            .id("setup-actions")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(edit)
            .child(decision)
    }

    fn render_edit_actions(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let start = Button::new(
            "setup-start",
            tr!(language, "setup.start"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.opening.update(cx, |opening, cx| opening.reset(cx));
            view.dispatch(&SetupAction::ResetStart, cx);
        }))
        .render(cx);
        let clear = Button::new(
            "setup-clear",
            tr!(language, "setup.clear"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.opening.update(cx, |opening, cx| opening.reset(cx));
            view.dispatch(&SetupAction::Clear, cx);
        }))
        .render(cx);
        let flip = Button::new(
            "setup-flip",
            tr!(language, "setup.flip"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.dispatch(&SetupAction::Flip, cx)))
        .render(cx);
        div()
            .id("setup-edit-actions")
            .flex()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .child(start)
            .child(clear)
            .child(flip)
    }

    fn render_decision_actions(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let apply = Button::new(
            "setup-apply",
            tr!(language, "setup.apply"),
            ButtonKind::Primary,
        )
        .disabled(!snapshot.can_apply)
        .on_click(cx.listener(|view, _, window, cx| view.decide(&SetupAction::Apply, window, cx)))
        .render(cx);
        let cancel = Button::new(
            "setup-cancel",
            tr!(language, "setup.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.dispatch(&SetupAction::Cancel, cx)))
        .render(cx);
        div()
            .id("setup-decision-actions")
            .flex()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .child(apply)
            .child(cancel)
    }

    pub(super) fn render_confirm(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        if !snapshot.confirm_apply {
            return None;
        }
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = tr!(language, "setup.confirm.title");
        let message = tr!(language, "setup.confirm.message");
        let actions = self.render_confirm_buttons(cx);
        let card = confirm_card(theme, title, message, actions)
            .track_focus(&self.confirm_focus)
            .on_key_down(cx.listener(|view, event, window, cx| {
                move_focus_inside(&view.confirm_focus, event, window, cx);
            }));
        Some(
            div()
                .id("setup-confirm-overlay")
                .debug_selector(|| "setup-confirm-overlay".to_owned())
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(theme.spacing.xl))
                .bg(theme.palette.background.opacity(0.75))
                .child(card),
        )
    }

    fn render_confirm_buttons(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let confirm = Button::new(
            "setup-confirm-apply",
            tr!(language, "setup.confirm.apply"),
            ButtonKind::Danger,
        )
        .on_click(cx.listener(|view, _, _, cx| view.dispatch(&SetupAction::ConfirmApply, cx)))
        .render(cx);
        let back = Button::new(
            "setup-confirm-cancel",
            tr!(language, "setup.confirm.cancel"),
            ButtonKind::Secondary,
        )
        .track_focus(self.confirm_back_focus.clone())
        .on_click(cx.listener(|view, _, window, cx| {
            view.decide(&SetupAction::DismissConfirm, window, cx);
        }))
        .render(cx);
        let theme = Theme::current(cx);
        div()
            .id("setup-confirm-actions")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .child(confirm)
            .child(back)
    }
}

fn confirm_card(
    theme: Theme,
    title: &'static str,
    message: &'static str,
    actions: Stateful<gpui::Div>,
) -> Stateful<gpui::Div> {
    div()
        .id("setup-confirm")
        .debug_selector(|| "setup-confirm".to_owned())
        .role(Role::Dialog)
        .aria_label(title)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.md))
        .min_w(px(280.0))
        .max_w(px(480.0))
        .p(px(theme.spacing.lg))
        .rounded(px(theme.radius.md))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .child(
            div()
                .id("setup-confirm-title")
                .role(Role::Heading)
                .aria_level(2)
                .text_size(px(theme.text.lg))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .id("setup-confirm-message")
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(message),
        )
        .child(actions)
}

fn labeled_input(
    spec: LabeledInput,
    input: Entity<TextInputView>,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = Theme::current(cx);
    let wrapper_id = format!("{}-wrap", spec.id);
    let debug_wrapper = wrapper_id.clone();
    let label_id = format!("{}-label", spec.id);
    let mut wrapper = div()
        .id(wrapper_id)
        .debug_selector(move || debug_wrapper)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .flex_1()
        .min_w(px(96.0))
        .child(
            div()
                .id(label_id)
                .role(Role::Label)
                .aria_label(spec.label)
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(spec.label),
        )
        .child(input);
    if let Some(error) = spec.error {
        let error_id = format!("{}-error", spec.id);
        wrapper = wrapper.child(
            div()
                .id(error_id)
                .role(Role::Alert)
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.danger)
                .child(error),
        );
    }
    wrapper
}
