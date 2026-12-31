use gpui::{
    App, ClickEvent, Context, ExternalPaths, FocusHandle, Focusable, IntoElement, Render, Role,
    Window, div, prelude::*, px,
};

use crate::apply_theme::Theme;
use crate::clean_database::render_cleaning;
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};

use super::{BrowseDatabasesState, ManageDatabasesEvent, ManageDatabasesView};

impl Focusable for ManageDatabasesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ManageDatabasesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(snapshot) = self.state.clone() else {
            return empty_page(theme);
        };
        let state = &snapshot.catalog;
        let page = base_page(theme)
            .child(self.render_title(language, theme, state))
            .child(self.render_toolbar(language, state, cx))
            .child(drop_hint(language, theme));
        let page = self.render_sections(page, &snapshot, cx);
        page.on_drop::<ExternalPaths>(cx.listener(|view, paths: &ExternalPaths, _, cx| {
            cx.stop_propagation();
            view.emit(ManageDatabasesEvent::DropImport(paths.paths().to_vec()), cx);
        }))
    }
}

fn empty_page(theme: Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id("manage-databases-view")
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.palette.background)
}

fn base_page(theme: Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id("manage-databases-view")
        .debug_selector(|| "manage-databases-view".to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .p(px(theme.spacing.lg))
        .relative()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .bg(theme.palette.background)
}

fn drop_hint(language: Language, theme: Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id("manage-drop-hint")
        .debug_selector(|| "manage-drop-hint".to_owned())
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(tr!(language, "manage.drop.hint"))
}

impl ManageDatabasesView {
    fn render_sections(
        &mut self,
        mut page: gpui::Stateful<gpui::Div>,
        snapshot: &BrowseDatabasesState,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let language = Language::current(cx);
        let state = &snapshot.catalog;
        let end_cleaning = cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::EndCleanUp, cx);
        });
        if let Some(error) = state.error() {
            page = page.child(catalogue_error(language, error, cx));
        }
        if let Some(question) = self.render_remove_question(language, state, cx) {
            page = page.child(question);
        }
        if let Some(form) = self.render_rename_form(language, state, cx) {
            page = page.child(form);
        }
        page = page
            .child(self.import.clone())
            .child(self.export.clone())
            .children(render_cleaning(&snapshot.clean, end_cleaning, cx))
            .child(self.render_entries(language, state, cx));
        if self.create_open {
            page = page.child(
                div()
                    .id("manage-create-layer")
                    .debug_selector(|| "manage-create-layer".to_owned())
                    .absolute()
                    .inset_0()
                    .child(self.create_dialog.clone()),
            );
        }
        page
    }

    fn render_title(
        &self,
        language: Language,
        theme: Theme,
        state: &kingfisher_app::browse_databases::ManageDatabasesState,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.md))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("manage-title")
                    .flex_none()
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "manage.title")),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(state.folder().to_string_lossy().to_string()),
            )
    }
}

fn catalogue_error(
    language: Language,
    error: &kingfisher_app::browse_databases::ManageDatabasesError,
    cx: &mut Context<ManageDatabasesView>,
) -> gpui::Stateful<gpui::Div> {
    let problem = super::translate_errors::error_problem(language, error);
    let dismiss = cx.listener(|view, _: &ClickEvent, _, cx| {
        view.emit(ManageDatabasesEvent::DismissError, cx);
    });
    render_notice(
        cx,
        Notice {
            id: "manage-error",
            dismiss_id: "manage-error-dismiss",
            problem: &problem,
        },
        dismiss,
    )
}
