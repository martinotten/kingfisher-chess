//! Confirmation and option-edit dialogs of the Engines page.

use gpui::{Context, Role, Stateful, div, prelude::*, px};

use super::view_state::EnginePaint;
use super::{EditTarget, InstallEngineView};
use crate::apply_theme::{Button, ButtonKind};
use crate::translate_text::{tr, tr_args};

fn panel(title: String, paint: EnginePaint) -> Stateful<gpui::Div> {
    let theme = paint.theme;
    div()
        .id("engines-dialog")
        .debug_selector(|| "engines-dialog".to_owned())
        .role(Role::Dialog)
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.md))
        .w(px(420.0))
        .max_w_full()
        .p(px(theme.spacing.lg))
        .rounded(px(theme.radius.md))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .text_color(theme.palette.text)
        .child(
            div()
                .id("engines-dialog-title")
                .debug_selector(|| "engines-dialog-title".to_owned())
                .role(Role::Heading)
                .aria_level(2)
                .text_size(px(theme.text.lg))
                .child(title),
        )
}

fn overlay(panel: Stateful<gpui::Div>, paint: EnginePaint) -> Stateful<gpui::Div> {
    let theme = paint.theme;
    div()
        .id("engines-dialog-overlay")
        .debug_selector(|| "engines-dialog-overlay".to_owned())
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p(px(theme.spacing.xl))
        .bg(theme.palette.background.opacity(0.75))
        .child(panel)
}

impl InstallEngineView {
    fn remove_row(&self) -> Option<&super::EngineRow> {
        let id = self.remove_target.as_ref()?;
        self.state.engines.iter().find(|row| row.engine.id() == id)
    }

    fn remove_name(&self) -> String {
        self.remove_row()
            .map(|row| row.engine.name().to_owned())
            .unwrap_or_default()
    }

    fn remove_managed(&self) -> bool {
        self.remove_row()
            .is_some_and(|row| row.engine.managed_folder().is_some())
    }

    fn render_remove_dialog(
        &self,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let title = tr!(paint.language, "engines.remove.title").to_owned();
        let name = self.remove_name();
        let question = if self.remove_managed() {
            tr_args!(
                paint.language,
                "engines.remove.question.managed",
                "name" => name
            )
        } else {
            tr_args!(
                paint.language,
                "engines.remove.question.external",
                "name" => name
            )
        };
        let cancel = Button::new(
            "engine-remove-cancel",
            tr!(paint.language, "common.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.close_remove(cx)))
        .render(cx);
        let confirm = Button::new(
            "engine-remove-confirm",
            tr!(paint.language, "engines.remove.confirm"),
            ButtonKind::Danger,
        )
        .on_click(cx.listener(|view, _, _, cx| view.confirm_remove(cx)))
        .render(cx);
        let body = panel(title, paint)
            .child(
                div()
                    .id("engine-remove-question")
                    .debug_selector(|| "engine-remove-question".to_owned())
                    .role(Role::Alert)
                    .aria_label(question.clone())
                    .text_size(px(paint.theme.text.sm))
                    .child(question),
            )
            .child(
                div()
                    .id("engines-dialog-actions")
                    .debug_selector(|| "engines-dialog-actions".to_owned())
                    .flex()
                    .justify_end()
                    .gap(px(paint.theme.spacing.sm))
                    .child(cancel)
                    .child(confirm),
            );
        overlay(body, paint)
    }

    fn edit_option_name(&self) -> String {
        match &self.edit_target {
            Some(EditTarget::StringOption { name, .. }) => name.clone(),
            None => String::new(),
        }
    }

    fn render_edit_dialog(
        &self,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let title = tr_args!(
            paint.language,
            "engines.option.edit_title",
            "name" => self.edit_option_name()
        );
        let cancel = Button::new(
            "engine-edit-cancel",
            tr!(paint.language, "common.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.close_edit(cx)))
        .render(cx);
        let save = Button::new(
            "engine-edit-save",
            tr!(paint.language, "engines.option.save"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.submit_edit(cx)))
        .render(cx);
        let body = panel(title, paint)
            .child(
                div()
                    .id("engine-edit-field")
                    .debug_selector(|| "engine-edit-field".to_owned())
                    .child(self.edit_input.clone()),
            )
            .child(
                div()
                    .id("engines-dialog-actions")
                    .debug_selector(|| "engines-dialog-actions".to_owned())
                    .flex()
                    .justify_end()
                    .gap(px(paint.theme.spacing.sm))
                    .child(cancel)
                    .child(save),
            );
        overlay(body, paint)
    }

    pub(super) fn render_dialog(
        &self,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        if self.remove_target.is_some() {
            self.render_remove_dialog(paint, cx)
        } else {
            self.render_edit_dialog(paint, cx)
        }
    }
}
