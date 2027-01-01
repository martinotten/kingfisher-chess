//! Rendering of the Files page tree, filters and empty states.

use gpui::{Context, Stateful, div, list, prelude::*, px};
use kingfisher_app::browse_files::FileKind;

use super::render_rows::kind_label;
use super::{BrowseFilesEvent, BrowseFilesView, FilesDialog, ViewPaint};
use crate::apply_theme::{Button, ButtonKind, EmptyState};
use crate::translate_text::tr;

#[derive(Clone, Copy)]
enum ToolbarAction {
    CreateFile,
    CreateFolder,
    Rename,
    Remove,
}

impl BrowseFilesView {
    fn toolbar_action(
        &self,
        action: ToolbarAction,
        paint: ViewPaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = paint.language;
        let (id, label, kind, enabled) = match action {
            ToolbarAction::CreateFile => (
                "files-create-file",
                tr!(language, "files.new_file"),
                ButtonKind::Secondary,
                true,
            ),
            ToolbarAction::CreateFolder => (
                "files-create-dir",
                tr!(language, "files.new_folder"),
                ButtonKind::Secondary,
                true,
            ),
            ToolbarAction::Rename => (
                "files-rename",
                tr!(language, "files.action.rename"),
                ButtonKind::Secondary,
                self.selected_row().is_some(),
            ),
            ToolbarAction::Remove => (
                "files-delete",
                tr!(language, "files.action.remove"),
                ButtonKind::DangerQuiet,
                self.selected_row().is_some(),
            ),
        };
        let mut button = Button::new(id, label, kind)
            .disabled(!enabled)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.run_toolbar_action(action, window, cx);
            }));
        if !enabled {
            button = button.hint(tr!(language, "files.selection_hint"));
        }
        button.render(cx)
    }

    fn run_toolbar_action(
        &mut self,
        action: ToolbarAction,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = match action {
            ToolbarAction::CreateFile => Some(FilesDialog::CreateFile),
            ToolbarAction::CreateFolder => Some(FilesDialog::CreateFolder),
            ToolbarAction::Rename => self.selected_row().map(|row| FilesDialog::Rename {
                path: row.path.clone(),
                folder: row.kind == FileKind::Folder,
            }),
            ToolbarAction::Remove => self.selected_row().map(|row| FilesDialog::Remove {
                path: row.path.clone(),
                name: row.name.clone(),
            }),
        };
        if let Some(dialog) = dialog {
            self.open_dialog(dialog, window, cx);
        }
    }

    fn practice_button(&self, paint: ViewPaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let row = self.selected_row();
        let path = row
            .filter(|row| row.kind == FileKind::Repertoire)
            .map(|row| row.path.clone());
        let label = tr!(paint.language, "files.action.practice");
        let button = Button::new("files-practice", label, ButtonKind::Secondary);
        let Some(path) = path else {
            let hint = tr!(paint.language, "files.practice_hint");
            return button.disabled(true).hint(hint).render(cx);
        };
        button
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit(BrowseFilesEvent::PracticeFile { path: path.clone() }, cx);
            }))
            .render(cx)
    }

    fn render_toolbar(&self, paint: ViewPaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let new_file = self.toolbar_action(ToolbarAction::CreateFile, paint, cx);
        let new_folder = self.toolbar_action(ToolbarAction::CreateFolder, paint, cx);
        let rename = self.toolbar_action(ToolbarAction::Rename, paint, cx);
        let remove = self.toolbar_action(ToolbarAction::Remove, paint, cx);
        let practice = self.practice_button(paint, cx);
        div()
            .id("files-toolbar")
            .debug_selector(|| "files-toolbar".to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("files-search-field")
                    .debug_selector(|| "files-search-field".to_owned())
                    .flex_1()
                    .min_w(px(theme.grow(200.0)))
                    .child(self.search.clone()),
            )
            .child(new_file)
            .child(new_folder)
            .child(practice)
            .child(rename)
            .child(remove)
            .when(self.selected_row().is_none(), |row| {
                row.child(
                    div()
                        .id("files-selection-hint")
                        .debug_selector(|| "files-selection-hint".to_owned())
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(tr!(paint.language, "files.selection_hint")),
                )
            })
    }

    fn render_header(&self, paint: ViewPaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let language = paint.language;
        let theme = paint.theme;
        let choose = Button::new(
            "files-change-dir",
            tr!(language, "files.choose_folder"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(BrowseFilesEvent::ChooseFolder, cx)))
        .render(cx);
        let refresh = Button::new(
            "files-refresh",
            tr!(language, "files.refresh"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(BrowseFilesEvent::Refresh, cx)))
        .render(cx);
        let path = self.root.display().to_string();
        div()
            .id("files-header")
            .debug_selector(|| "files-header".to_owned())
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "files.title")),
            )
            .child(
                div()
                    .id("files-root-path")
                    .debug_selector(|| "files-root-path".to_owned())
                    .aria_label(path.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(path),
            )
            .child(refresh)
            .child(choose)
    }

    fn filter_button(
        &self,
        kind: Option<FileKind>,
        paint: ViewPaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = paint.language;
        let (id, label) = match kind {
            Some(kind) => (
                format!("files-filter-{}", kind.as_str()),
                kind_label(language, kind),
            ),
            None => (
                "files-filter-all".to_owned(),
                tr!(language, "files.filter.all"),
            ),
        };
        let active = self.filter() == kind;
        Button::new(
            id,
            label,
            if active {
                ButtonKind::Chosen
            } else {
                ButtonKind::Secondary
            },
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            let next = if kind.is_some() && view.filter() == kind {
                None
            } else {
                kind
            };
            view.set_filter(next, cx);
        }))
        .render(cx)
    }

    fn render_filters(&self, paint: ViewPaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let mut row = div()
            .id("files-filters")
            .debug_selector(|| "files-filters".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(paint.language, "files.filter.label"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(self.filter_button(None, paint, cx));
        for kind in FileKind::FILE_KINDS {
            row = row.child(self.filter_button(Some(kind), paint, cx));
        }
        row
    }

    fn render_failure(
        &self,
        paint: ViewPaint,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let problem = self.failure.as_ref()?;
        let theme = paint.theme;
        let retry = Button::new(
            "files-retry",
            tr!(paint.language, "files.retry"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(BrowseFilesEvent::Refresh, cx)))
        .render(cx);
        let message = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.danger)
                    .child(problem.message.clone()),
            )
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.text)
                    .child(problem.action),
            );
        Some(
            div()
                .id("files-failure")
                .debug_selector(|| "files-failure".to_owned())
                .role(gpui::Role::Alert)
                .aria_label(format!("{} {}", problem.message, problem.action))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme.spacing.sm))
                .w_full()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.danger)
                .bg(theme.palette.danger_surface)
                .child(message)
                .child(retry),
        )
    }

    fn render_empty(&self, paint: ViewPaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let language = paint.language;
        let searching = !self.search_text().trim().is_empty() || self.filter().is_some();
        let (title, description) = if searching {
            (
                tr!(language, "files.empty.search_title"),
                tr!(language, "files.empty.search_description"),
            )
        } else {
            (
                tr!(language, "files.empty.title"),
                tr!(language, "files.empty.description"),
            )
        };
        div()
            .id("files-empty-state")
            .debug_selector(|| "files-empty-state".to_owned())
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .child(EmptyState::new("files-empty-state", title, description).render(cx))
    }

    fn render_body(&self, paint: ViewPaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let mut body = div()
            .id("files-body")
            .debug_selector(|| "files-body".to_owned())
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex_col()
            .gap(px(theme.spacing.xs));
        if let Some(failure) = self.render_failure(paint, cx) {
            return body.child(failure);
        }
        if self.loading && self.visible.is_empty() {
            let label = tr!(paint.language, "files.loading");
            return body.child(
                div()
                    .id("files-loading")
                    .debug_selector(|| "files-loading".to_owned())
                    .role(gpui::Role::Status)
                    .aria_label(label)
                    .p(px(theme.spacing.md))
                    .text_color(theme.palette.muted_text)
                    .child(label),
            );
        }
        if self.visible.is_empty() {
            return body.child(self.render_empty(paint, cx));
        }
        let rows = cx.processor(|view, index: usize, _, cx| {
            view.render_row(index, ViewPaint::new(cx), cx)
                .into_any_element()
        });
        body = body.child(
            div()
                .id("files-tree")
                .debug_selector(|| "files-tree".to_owned())
                .role(gpui::Role::List)
                .aria_label(tr!(paint.language, "files.tree.label"))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(list(self.list_state.clone(), rows).size_full()),
        );
        body
    }

    pub(super) fn render_page(&self, paint: ViewPaint, cx: &mut Context<Self>) -> gpui::Div {
        let header = self.render_header(paint, cx);
        let toolbar = self.render_toolbar(paint, cx);
        let filters = self.render_filters(paint, cx);
        let body = self.render_body(paint, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(paint.theme.spacing.sm))
            .size_full()
            .p(px(paint.theme.spacing.lg))
            .bg(paint.theme.palette.background)
            .text_color(paint.theme.palette.text)
            .child(header)
            .child(toolbar)
            .child(filters)
            .child(body)
    }
}
