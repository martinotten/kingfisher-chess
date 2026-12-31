//! Modal dialogs for creating, renaming and removing file entries.

use gpui::{Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::browse_files::FileKind;

use super::render_rows::kind_label;
use super::{BrowseFilesView, FilesDialog, ViewPaint};
use crate::apply_theme::{Button, ButtonKind, move_focus_inside};
use crate::translate_text::{Language, tr, tr_args};

fn dialog_title(language: Language, dialog: &FilesDialog) -> String {
    match dialog {
        FilesDialog::CreateFile => tr!(language, "files.dialog.create_file").to_owned(),
        FilesDialog::CreateFolder => tr!(language, "files.dialog.create_folder").to_owned(),
        FilesDialog::Rename { folder: true, .. } => {
            tr!(language, "files.dialog.rename_folder").to_owned()
        }
        FilesDialog::Rename { .. } => tr!(language, "files.dialog.rename_file").to_owned(),
        FilesDialog::Remove { .. } => tr!(language, "files.dialog.remove").to_owned(),
    }
}

fn confirm_label(language: Language, dialog: &FilesDialog) -> &'static str {
    match dialog {
        FilesDialog::CreateFile | FilesDialog::CreateFolder => tr!(language, "files.dialog.create"),
        FilesDialog::Rename { .. } => tr!(language, "files.action.rename"),
        FilesDialog::Remove { .. } => tr!(language, "files.action.remove"),
    }
}

impl BrowseFilesView {
    fn kind_choice(&self, paint: ViewPaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let language = paint.language;
        let mut row = div()
            .id("files-dialog-kind")
            .debug_selector(|| "files-dialog-kind".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "files.dialog.kind_label"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs));
        for kind in FileKind::FILE_KINDS {
            let active = self.dialog_kind == kind;
            row = row.child(
                Button::new(
                    format!("files-dialog-kind-{}", kind.as_str()),
                    kind_label(language, kind),
                    if active {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Secondary
                    },
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.dialog_kind = kind;
                    cx.notify();
                }))
                .render(cx),
            );
        }
        row
    }

    fn dialog_content(
        &self,
        dialog: &FilesDialog,
        paint: ViewPaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let language = paint.language;
        match dialog {
            FilesDialog::Remove { name, .. } => div()
                .id("files-dialog-question")
                .debug_selector(|| "files-dialog-question".to_owned())
                .role(Role::Alert)
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("files-dialog-question-text")
                        .aria_label(tr_args!(
                            language,
                            "files.dialog.remove_question",
                            "name" => name.clone()
                        ))
                        .text_size(px(theme.text.sm))
                        .child(tr_args!(
                            language,
                            "files.dialog.remove_question",
                            "name" => name.clone()
                        )),
                ),
            FilesDialog::CreateFile => div()
                .id("files-dialog-content")
                .flex()
                .flex_col()
                .gap(px(theme.spacing.sm))
                .child(self.dialog_field())
                .child(self.kind_choice(paint, cx)),
            _ => self.dialog_field(),
        }
    }

    fn dialog_field(&self) -> Stateful<gpui::Div> {
        div()
            .id("files-dialog-field")
            .debug_selector(|| "files-dialog-field".to_owned())
            .child(self.dialog_input.clone())
    }

    fn dialog_actions(
        &self,
        dialog: &FilesDialog,
        paint: ViewPaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let cancel = Button::new(
            "files-dialog-cancel",
            tr!(paint.language, "common.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.close_dialog(cx)))
        .render(cx);
        let danger = matches!(dialog, FilesDialog::Remove { .. });
        let confirm = Button::new(
            "files-dialog-confirm",
            confirm_label(paint.language, dialog),
            if danger {
                ButtonKind::Danger
            } else {
                ButtonKind::Primary
            },
        )
        .on_click(cx.listener(|view, _, _, cx| view.confirm_dialog(cx)));
        let confirm = if danger {
            confirm.track_focus(self.remove_focus.clone())
        } else {
            confirm
        }
        .render(cx);
        div()
            .id("files-dialog-actions")
            .debug_selector(|| "files-dialog-actions".to_owned())
            .flex()
            .justify_end()
            .gap(px(theme.spacing.sm))
            .child(cancel)
            .child(confirm)
    }

    pub(super) fn render_dialog(
        &self,
        paint: ViewPaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let Some(dialog) = self.dialog.clone() else {
            return div()
                .id("files-dialog-missing")
                .debug_selector(|| "files-dialog-missing".to_owned());
        };
        let theme = paint.theme;
        let title = dialog_title(paint.language, &dialog);
        let panel = div()
            .id("files-dialog")
            .debug_selector(|| "files-dialog".to_owned())
            .role(Role::Dialog)
            .aria_label(title.clone())
            .track_focus(&self.dialog_focus)
            .on_key_down(cx.listener(|view, event, window, cx| {
                move_focus_inside(&view.dialog_focus, event, window, cx);
            }))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w(px(460.0))
            .max_w_full()
            .p(px(theme.spacing.lg))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .text_color(theme.palette.text)
            .child(
                div()
                    .id("files-dialog-title")
                    .debug_selector(|| "files-dialog-title".to_owned())
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .child(title),
            )
            .child(self.dialog_content(&dialog, paint, cx))
            .child(self.dialog_actions(&dialog, paint, cx));
        div()
            .id("files-dialog-overlay")
            .debug_selector(|| "files-dialog-overlay".to_owned())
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
}
