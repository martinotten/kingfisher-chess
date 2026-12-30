//! Root panel, empty states and action errors of the analysis view.

use gpui::{AnyElement, Context, IntoElement, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::analyse_position::AnalysisSnapshot;

use super::translate_errors::{Problem, analyse_error_problem, problem_aria};
use super::{AnalysisEvent, AnalysisView};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme, panel_header};
use crate::translate_text::{Language, tr};

impl AnalysisView {
    pub(crate) fn render_analysis(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.displayed.clone() else {
            return self.render_missing(language, cx).into_any_element();
        };
        let body: AnyElement = if snapshot.engines.is_empty() {
            self.render_no_engines(language, cx).into_any_element()
        } else {
            self.render_engines(&snapshot, window, cx)
                .into_any_element()
        };
        div()
            .id("analysis-view")
            .debug_selector(|| "analysis-view".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "analysis.view.label"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(panel_header(
                cx,
                "analysis-title",
                tr!(language, "analysis.panel.title"),
            ))
            .children(self.render_action_error(cx))
            .child(body)
            .into_any_element()
    }

    fn render_missing(&self, language: Language, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        div()
            .id("analysis-view-missing")
            .debug_selector(|| "analysis-view-missing".to_owned())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                EmptyState::new(
                    "analysis-missing-state",
                    tr!(language, "analysis.missing.title"),
                    tr!(language, "analysis.missing.description"),
                )
                .render(cx),
            )
    }

    fn render_no_engines(&self, language: Language, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let button = Button::new(
            "analysis-install-engine",
            tr!(language, "analysis.empty.install"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit_event(AnalysisEvent::InstallEngine, cx);
        }))
        .render(cx);
        div()
            .id("analysis-no-engines")
            .debug_selector(|| "analysis-no-engines".to_owned())
            .bg(theme.palette.background)
            .rounded(px(theme.radius.sm))
            .child(
                EmptyState::new(
                    "analysis-empty-state",
                    tr!(language, "analysis.empty.title"),
                    tr!(language, "analysis.empty.description"),
                )
                .action(button)
                .render(cx),
            )
    }

    fn render_engines(
        &mut self,
        snapshot: &AnalysisSnapshot,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut cards = div()
            .id("analysis-engines")
            .debug_selector(|| "analysis-engines".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0();
        for engine in &snapshot.engines {
            cards = cards.child(self.render_engine_card(engine, window, cx));
        }
        cards
            .role(Role::List)
            .aria_label(tr!(language, "analysis.engines.label"))
    }

    fn render_action_error(&self, cx: &mut Context<Self>) -> Option<Stateful<gpui::Div>> {
        let error = self.action_error.as_ref()?;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let problem = analyse_error_problem(language, error);
        let aria = problem_aria(language, &problem);
        let dismiss = Button::new(
            "analysis-error-dismiss",
            tr!(language, "common.dismiss"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.action_error = None;
            cx.notify();
        }))
        .render(cx);
        Some(
            div()
                .id("analysis-action-error")
                .debug_selector(|| "analysis-action-error".to_owned())
                .role(Role::Alert)
                .aria_label(aria)
                .flex()
                .items_start()
                .justify_between()
                .gap(px(theme.spacing.sm))
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.danger)
                .bg(theme.palette.danger_surface)
                .child(problem_body(problem, theme))
                .child(dismiss),
        )
    }
}

fn problem_body(problem: Problem, theme: Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.danger)
                .child(problem.message),
        )
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.text)
                .child(problem.action),
        )
}
