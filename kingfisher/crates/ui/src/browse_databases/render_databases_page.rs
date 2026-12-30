use gpui::{
    App, ClickEvent, Context, ExternalPaths, FocusHandle, Focusable, IntoElement, Render, Role,
    Window, div, prelude::*, px,
};

use crate::apply_theme::Theme;
use crate::report_problem::{Notice, Problem, render_notice};
use crate::translate_text::{Language, tr, tr_args};

use super::{ManageDatabasesEvent, ManageDatabasesView};

impl Focusable for ManageDatabasesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ManageDatabasesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(state) = self.state.clone() else {
            return div()
                .id("manage-databases-view")
                .flex()
                .flex_col()
                .size_full()
                .bg(theme.palette.background);
        };
        let mut page = div()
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
            .child(self.render_title(language, theme, &state))
            .child(self.render_toolbar(language, &state, cx))
            .child(
                div()
                    .id("manage-drop-hint")
                    .debug_selector(|| "manage-drop-hint".to_owned())
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "manage.drop.hint")),
            );
        if let Some(error) = state.error() {
            page = page.child(catalogue_error(language, error, cx));
        }
        if let Some(question) = self.render_remove_question(language, &state, cx) {
            page = page.child(question);
        }
        if let Some(form) = self.render_rename_form(language, &state, cx) {
            page = page.child(form);
        }
        page = page
            .child(self.create.clone())
            .child(self.import.clone())
            .child(self.export.clone())
            .child(self.render_entries(language, &state, cx));
        page.on_drop::<ExternalPaths>(cx.listener(|view, paths: &ExternalPaths, _, cx| {
            view.emit(ManageDatabasesEvent::DropImport(paths.paths().to_vec()), cx);
        }))
    }
}

impl ManageDatabasesView {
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
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "manage.title")),
            )
            .child(
                div()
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
    let problem = Problem::new(
        tr_args!(language, "manage.error.message", "detail" => error.to_string()),
        tr!(language, "manage.error.action"),
    );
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
