use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::report_problem::{Notice, Problem, render_notice};
use crate::translate_text::{Language, tr};
use gpui::{
    App, ClickEvent, Context, FocusHandle, Focusable, IntoElement, Render, Role, Stateful, Window,
    div, prelude::*, px,
};
use kingfisher_app::explore_position::ExplorePositionState;

use super::{ExplorePositionEvent, ExplorePositionView};

impl Focusable for ExplorePositionView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.moves_focus.clone()
    }
}

impl Render for ExplorePositionView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let panel = base_panel(language, theme);
        let Some(state) = self.displayed.clone().filter(|state| {
            state.request().is_some()
                || state.is_running()
                || state.error().is_some()
                || state.visible_stats().is_some()
        }) else {
            return panel.child(empty_panel(language, cx));
        };
        self.render_state(panel, state.as_ref(), cx)
    }
}

impl ExplorePositionView {
    fn render_state(
        &mut self,
        mut panel: Stateful<gpui::Div>,
        state: &ExplorePositionState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        if let Some(name) = state
            .request()
            .and_then(|request| request.database.file_stem())
        {
            panel = panel.child(database_name(&name.to_string_lossy(), theme));
        }
        if let Some(problem) = Self::error_problem(language, state) {
            panel = panel.child(error_notice(&problem, cx));
        }
        if state.visible_stats().is_none() {
            return panel.child(working_panel(language, theme, state.is_running(), cx));
        }
        if state.is_running() {
            panel = panel.child(cancel_button(language, cx));
        }
        panel.child(self.render_moves(language, theme, cx))
    }
}

/// Names the searched database below the title.
fn database_name(name: &str, theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id("explore-database")
        .debug_selector(|| "explore-database".to_owned())
        .w_full()
        .flex_none()
        .truncate()
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(name.to_owned())
}

fn base_panel(language: Language, theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id("explore-position-view")
        .debug_selector(|| "explore-position-view".to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
        .h_full()
        .min_h_0()
        .bg(theme.palette.background)
        .p(px(theme.spacing.sm))
        .overflow_y_scroll()
        .child(
            div()
                .id("explore-position-title")
                .role(Role::Heading)
                .aria_level(2)
                .text_size(px(theme.text.lg))
                .text_color(theme.palette.text)
                .child(tr!(language, "explore.title")),
        )
}

fn empty_panel(language: Language, cx: &mut Context<ExplorePositionView>) -> Stateful<gpui::Div> {
    div()
        .id("explore-empty-wrap")
        .debug_selector(|| "explore-empty".to_owned())
        .child(
            EmptyState::new(
                "explore-empty",
                tr!(language, "explore.empty.title"),
                tr!(language, "explore.empty.description"),
            )
            .render(cx),
        )
}

fn error_notice(problem: &Problem, cx: &mut Context<ExplorePositionView>) -> Stateful<gpui::Div> {
    let dismiss = cx.listener(|view, _: &ClickEvent, _, cx| {
        view.emit(ExplorePositionEvent::DismissError, cx);
    });
    render_notice(
        cx,
        Notice {
            id: "explore-error",
            dismiss_id: "explore-error-dismiss",
            problem,
        },
        dismiss,
    )
}

fn cancel_button(language: Language, cx: &mut Context<ExplorePositionView>) -> Stateful<gpui::Div> {
    Button::new(
        "explore-cancel",
        tr!(language, "explore.cancel"),
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(|view, _, _, cx| view.emit(ExplorePositionEvent::Cancel, cx)))
    .render(cx)
}

fn working_panel(
    language: Language,
    theme: Theme,
    running: bool,
    cx: &mut Context<ExplorePositionView>,
) -> Stateful<gpui::Div> {
    let cancel = Button::new(
        "explore-cancel",
        tr!(language, "explore.cancel"),
        ButtonKind::Secondary,
    )
    .disabled(!running)
    .on_click(cx.listener(|view, _, _, cx| view.emit(ExplorePositionEvent::Cancel, cx)))
    .render(cx);
    div()
        .id("explore-working")
        .debug_selector(|| "explore-working".to_owned())
        .role(Role::Status)
        .aria_label(tr!(language, "explore.working"))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(tr!(language, "explore.working")),
        )
        .child(cancel)
}
