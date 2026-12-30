//! Reserved line slots, principal variations and failure text of an engine card.

use gpui::{Context, Div, KeyDownEvent, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::analyse_position::{EngineAnalysis, EngineStatus, ShownLines};
use kingfisher_app::run_engine::{EngineError, SearchLine};

use super::format_score::{LineToken, build_line_tokens, format_score};
use super::render_engine_card::is_activation;
use super::resolve_error::{engine_error_problem, problem_aria};
use super::{AnalysisEvent, AnalysisView};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

const LINE_HEIGHT: f32 = 46.0;
const LINE_GAP: f32 = 4.0;

#[derive(Clone, Copy)]
struct LineRowRef<'a> {
    engine: &'a EngineAnalysis,
    index: usize,
    line: &'a SearchLine,
}

#[derive(Clone, Copy)]
struct TokenRef<'a> {
    engine: &'a str,
    line_index: usize,
    token_index: usize,
    token: &'a LineToken,
}

impl AnalysisView {
    pub(super) fn render_lines(
        &self,
        engine: &EngineAnalysis,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let slots = usize::from(engine.settings.lines.get()).max(1);
        let height = LINE_HEIGHT * slots as f32 + LINE_GAP * slots.saturating_sub(1) as f32;
        let area = line_area(engine, cx);
        if let EngineStatus::Failed(error) = &engine.status {
            return area
                .min_h(px(height.max(72.0)))
                .child(self.render_failure(error, cx));
        }
        if let ShownLines::NoLegalMoves { .. } = &engine.lines {
            return area
                .h(px(height))
                .justify_center()
                .child(no_legal_badge(engine, language, theme));
        }
        let mut area = area.h(px(height));
        for index in 0..slots {
            area = area.child(self.line_slot(engine, index, cx));
        }
        area
    }

    fn line_slot(
        &self,
        engine: &EngineAnalysis,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        if let Some(line) = engine.lines.lines().get(index) {
            return self.render_line_row(
                LineRowRef {
                    engine,
                    index,
                    line,
                },
                cx,
            );
        }
        div()
            .id(SharedString::from(format!(
                "analysis-line-placeholder-{}-{index}",
                engine.id.as_str()
            )))
            .flex_none()
            .h(px(LINE_HEIGHT))
            .w_full()
            .rounded(px(theme.radius.xs))
            .bg(theme.palette.panel)
    }

    fn render_failure(&self, error: &EngineError, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let problem = engine_error_problem(language, error);
        let aria = problem_aria(language, &problem);
        div()
            .id("analysis-engine-failure")
            .debug_selector(|| "analysis-engine-failure".to_owned())
            .role(Role::Alert)
            .aria_label(aria)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .min_w_0()
            .pt(px(theme.spacing.xs))
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.danger)
                    .child(problem.message),
            )
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(problem.action),
            )
    }

    fn render_line_row(&self, item: LineRowRef<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let score_caption = tr!(language, "analysis.stat.score");
        let score = format_score(language, Some(item.line.score));
        let score_value = score.clone();
        let score_aria = tr_args!(
            language,
            "analysis.stat.aria",
            "label" => score_caption,
            "value" => score_value
        );
        let debug_id = format!("analysis-line-{}-{}", item.engine.id.as_str(), item.index);
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .flex_none()
            .h(px(LINE_HEIGHT))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .id(SharedString::from(format!(
                        "analysis-line-score-{}-{}",
                        item.engine.id.as_str(),
                        item.index
                    )))
                    .role(Role::Group)
                    .aria_label(score_aria)
                    .flex_none()
                    .w(px(62.0))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(score),
            )
            .child(self.token_row(item, cx))
    }

    fn token_row(&self, item: LineRowRef<'_>, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let tokens = build_line_tokens(item.engine.lines.position(), &item.line.pv);
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_w_0()
            .max_h(px(LINE_HEIGHT))
            .overflow_hidden();
        for (token_index, token) in tokens.iter().enumerate() {
            row = row.child(self.token_button(
                TokenRef {
                    engine: item.engine.id.as_str(),
                    line_index: item.index,
                    token_index,
                    token,
                },
                cx,
            ));
        }
        row
    }

    fn token_button(&self, item: TokenRef<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let token_label = item.token.label.clone();
        let token_aria = tr_args!(language, "analysis.play_to", "move" => token_label);
        let debug_id = format!(
            "analysis-token-{}-{}-{}",
            item.engine, item.line_index, item.token_index
        );
        let click_moves = item.token.moves.clone();
        let key_moves = item.token.moves.clone();
        div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(Role::Button)
            .aria_label(token_aria)
            .tab_index(0)
            .flex_none()
            .px(px(theme.spacing.xs))
            .py(px(1.0))
            .rounded(px(theme.radius.xs))
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.accent_foreground)
            .cursor_pointer()
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.play_token(click_moves.clone(), cx);
            }))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                view.key_token(&key_moves, event, cx);
            }))
            .child(item.token.label.clone())
    }

    fn play_token(&self, moves: Vec<shakmaty::Move>, cx: &mut gpui::App) {
        self.emit_event(AnalysisEvent::PlayLine { moves }, cx);
    }

    fn key_token(&self, moves: &[shakmaty::Move], event: &KeyDownEvent, cx: &mut gpui::App) {
        if is_activation(event) {
            self.play_token(moves.to_vec(), cx);
        }
    }
}

fn line_area(engine: &EngineAnalysis, cx: &gpui::App) -> Stateful<Div> {
    let language = Language::current(cx);
    let name = engine.id.as_str().to_owned();
    let area_id = format!("analysis-lines-{}", engine.id.as_str());
    let aria = tr_args!(language, "analysis.lines.label", "engine" => name);
    div()
        .id(area_id.clone())
        .debug_selector(move || area_id)
        .role(Role::List)
        .aria_label(aria)
        .flex()
        .flex_col()
        .gap(px(LINE_GAP))
        .w_full()
        .min_w_0()
        .overflow_hidden()
}

fn no_legal_badge(engine: &EngineAnalysis, language: Language, theme: Theme) -> Stateful<Div> {
    let message = tr!(language, "analysis.no_legal_moves");
    div()
        .id(SharedString::from(format!(
            "analysis-no-legal-moves-{}",
            engine.id.as_str()
        )))
        .role(Role::Status)
        .aria_label(message)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(message)
}
