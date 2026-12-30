//! Root panel, empty states and action errors of the analysis view.

use gpui::{AnyElement, Context, IntoElement, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::analyse_position::AnalysisSnapshot;

use super::translate_errors::analyse_error_problem;
use super::{AnalysisEvent, AnalysisView};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme, panel_header};
use crate::report_problem::{Notice, render_notice};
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
        let title = tr!(language, "analysis.empty.title");
        let description = tr!(language, "analysis.empty.description");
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
            .role(Role::Group)
            .aria_label(title.to_owned())
            .aria_description(description)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .w_full()
            .p(px(theme.spacing.xs))
            .bg(theme.palette.background)
            .rounded(px(theme.radius.sm))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(title),
            )
            .child(button)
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
        let problem = analyse_error_problem(Language::current(cx), error);
        Some(render_notice(
            cx,
            Notice {
                id: "analysis-action-error",
                dismiss_id: "analysis-error-dismiss",
                problem: &problem,
            },
            cx.listener(|view, _, _, cx| {
                view.action_error = None;
                cx.notify();
            }),
        ))
    }
}
