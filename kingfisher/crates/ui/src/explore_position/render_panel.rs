use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};
use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, Render, Role, Window, div, prelude::*, px,
};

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
        let mut panel = div()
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
            );
        let Some(state) = self.displayed.clone().filter(|state| {
            state.request().is_some()
                || state.is_running()
                || state.error().is_some()
                || state.visible_stats().is_some()
        }) else {
            return panel.child(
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
                    ),
            );
        };
        if let Some(problem) = Self::error_problem(language, &state) {
            let dismiss = cx.listener(|view, _: &gpui::ClickEvent, _, cx| {
                view.emit(ExplorePositionEvent::DismissError, cx);
            });
            panel = panel.child(render_notice(
                cx,
                Notice {
                    id: "explore-error",
                    dismiss_id: "explore-error-dismiss",
                    problem: &problem,
                },
                dismiss,
            ));
        }
        if state.visible_stats().is_none() {
            let cancel = Button::new(
                "explore-cancel",
                tr!(language, "explore.cancel"),
                ButtonKind::Secondary,
            )
            .disabled(!state.is_running())
            .on_click(cx.listener(|view, _, _, cx| view.emit(ExplorePositionEvent::Cancel, cx)))
            .render(cx);
            return panel.child(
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
                    .child(cancel),
            );
        }
        if state.is_running() {
            let cancel = Button::new(
                "explore-cancel",
                tr!(language, "explore.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _, _, cx| view.emit(ExplorePositionEvent::Cancel, cx)))
            .render(cx);
            panel = panel.child(cancel);
        }
        let moves = self.render_moves(language, theme, cx);
        let games = self.render_games(language, theme, cx);
        panel.child(moves).child(games)
    }
}
