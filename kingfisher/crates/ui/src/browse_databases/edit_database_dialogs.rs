use gpui::{ClickEvent, Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::browse_databases::ManageDatabasesState;

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr, tr_args};

use super::{ManageDatabasesEvent, ManageDatabasesView};

impl ManageDatabasesView {
    pub(super) fn render_rename_form(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let question = state.rename_question()?;
        let theme = Theme::current(cx);
        let save = Button::new(
            "manage-rename-save",
            tr!(language, "manage.rename.save"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::ConfirmRename, cx);
        }))
        .render(cx);
        let cancel = Button::new(
            "manage-rename-cancel",
            tr!(language, "manage.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::CancelRename, cx);
        }))
        .render(cx);
        Some(
            div()
                .id("manage-rename-form")
                .role(Role::Group)
                .aria_label(tr_args!(
                    language,
                    "manage.rename.heading",
                    "name" => question.from.to_string_lossy().to_string()
                ))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.accent)
                .bg(theme.palette.panel)
                .child(
                    div()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.text)
                        .child(tr_args!(
                            language,
                            "manage.rename.heading",
                            "name" => question.from.to_string_lossy().to_string()
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(theme.spacing.xs))
                        .child(self.rename_input.clone())
                        .child(save)
                        .child(cancel),
                ),
        )
    }

    pub(super) fn render_remove_question(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let question = state.remove_question()?;
        let theme = Theme::current(cx);
        let remove = Button::new(
            "manage-remove-confirm",
            tr!(language, "manage.remove.confirm"),
            ButtonKind::Danger,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::ConfirmRemove, cx);
        }))
        .render(cx);
        let cancel = Button::new(
            "manage-remove-cancel",
            tr!(language, "manage.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::CancelRemove, cx);
        }))
        .render(cx);
        Some(
            div()
                .id("manage-remove-question")
                .role(Role::Group)
                .aria_label(tr_args!(
                    language,
                    "manage.remove.question",
                    "title" => question.title.clone()
                ))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(theme.spacing.sm))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.danger)
                .bg(theme.palette.danger_surface)
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.text)
                        .child(tr_args!(
                            language,
                            "manage.remove.question",
                            "title" => question.title.clone()
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(theme.spacing.xs))
                        .child(cancel)
                        .child(remove),
                ),
        )
    }
}
