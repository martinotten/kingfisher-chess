//! Reserved line slots, principal variations and failure text of an engine card.

mod render_preview;
mod render_tokens;

use self::render_tokens::TokenLineRef;

use gpui::{
    Context, Div, FocusHandle, KeyDownEvent, Role, SharedString, Stateful, Window, div, prelude::*,
    px,
};
use kingfisher_app::analyse_position::{EngineAnalysis, EngineStatus, ShownLines};
use kingfisher_app::run_engine::{EngineError, SearchLine};

use super::format_score::{build_line_tokens, format_score, score_for_position};
use super::render_line_parts::{LINE_GAP, line_area, no_legal_badge};
use super::translate_errors::engine_error_problem;
use super::{AnalysisEvent, AnalysisView, LineKey};
use crate::apply_theme::Theme;
use crate::report_problem::aria_label;
use crate::translate_text::{Language, tr, tr_args};

const LINE_HEIGHT: f32 = 46.0;

#[derive(Clone, Copy)]
struct LineRowRef<'a> {
    engine: &'a EngineAnalysis,
    index: usize,
    line: &'a SearchLine,
    window: &'a Window,
}

#[derive(Clone, Copy)]
struct LineSlotRef<'a> {
    engine: &'a EngineAnalysis,
    index: usize,
    window: &'a Window,
}

impl AnalysisView {
    pub(super) fn render_lines(
        &mut self,
        engine: &EngineAnalysis,
        window: &Window,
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
            area = area.child(self.line_slot(
                LineSlotRef {
                    engine,
                    index,
                    window,
                },
                cx,
            ));
        }
        area
    }

    fn line_slot(&mut self, slot: LineSlotRef<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        if let Some(line) = slot.engine.lines.lines().get(slot.index) {
            return self.render_line_row(
                LineRowRef {
                    engine: slot.engine,
                    index: slot.index,
                    line,
                    window: slot.window,
                },
                cx,
            );
        }
        div()
            .id(SharedString::from(format!(
                "analysis-line-placeholder-{}-{}",
                slot.engine.id.as_str(),
                slot.index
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
        let aria = aria_label(language, &problem);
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

    fn render_line_row(&mut self, item: LineRowRef<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let score = line_score(item, language, theme);
        let debug_id = format!("analysis-line-{}-{}", item.engine.id.as_str(), item.index);
        let key = LineKey {
            engine: item.engine.id.clone(),
            index: item.index,
        };
        let focus = self.ensure_line_focus(&key, cx);
        let focused_cursor = self.line_cursor(&key, item.window, cx);
        let focused = focused_cursor.is_some();
        let tokens = build_line_tokens(item.engine.lines.position(), &item.line.pv);
        let cursor = focused_cursor
            .unwrap_or(0)
            .min(tokens.len().saturating_sub(1));
        let key_for_handler = key.clone();
        let line = div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .track_focus(&focus)
            .key_context("analysis_line")
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .flex_none()
            .h(px(LINE_HEIGHT))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(theme.radius.xs))
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(move |view, event, window, cx| {
                if view.key_line(&key_for_handler, event, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(score);
        let line_ref = TokenLineRef {
            start: item.engine.lines.position(),
            key: &key,
            tokens: &tokens,
            cursor,
            focused,
            focus: &focus,
        };
        line.child(self.token_row(&line_ref, cx))
    }

    fn ensure_line_focus(&mut self, key: &LineKey, cx: &mut Context<Self>) -> FocusHandle {
        if let Some(handle) = self.line_focus.get(key) {
            return handle.clone();
        }
        let handle = cx.focus_handle().tab_stop(true).tab_index(0);
        self.line_focus.insert(key.clone(), handle.clone());
        handle
    }

    fn key_line(&mut self, key: &LineKey, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if event.keystroke.modifiers.modified() {
            return false;
        }
        match event.keystroke.key.as_str() {
            "left" => {
                self.move_line_cursor(key, -1, cx);
                true
            }
            "right" => {
                self.move_line_cursor(key, 1, cx);
                true
            }
            "enter" | "space" => {
                self.play_line_at_cursor(key, cx);
                true
            }
            _ => false,
        }
    }

    fn move_line_cursor(&mut self, key: &LineKey, offset: isize, cx: &mut Context<Self>) {
        let count = self.line_token_count(key);
        if count == 0 {
            return;
        }
        let last = count.saturating_sub(1) as isize;
        let cursor = self.line_cursors.entry(key.clone()).or_insert(0);
        *cursor = (*cursor as isize + offset).clamp(0, last) as usize;
        cx.notify();
    }

    fn play_line_at_cursor(&self, key: &LineKey, cx: &mut Context<Self>) {
        let index = self.line_cursors.get(key).copied().unwrap_or(0);
        self.play_line_at_index(key, index, cx);
    }

    fn play_line_at_index(&self, key: &LineKey, index: usize, cx: &mut Context<Self>) {
        if let Some(moves) = self.line_token_moves(key, index) {
            self.play_token(moves, cx);
        }
    }

    fn line_token_count(&self, key: &LineKey) -> usize {
        self.shown_line(key)
            .map_or(0, |(position, pv)| build_line_tokens(position, pv).len())
    }

    fn line_token_moves(&self, key: &LineKey, index: usize) -> Option<Vec<shakmaty::Move>> {
        let (position, pv) = self.shown_line(key)?;
        build_line_tokens(position, pv)
            .get(index)
            .map(|token| token.moves.clone())
    }

    fn shown_line(&self, key: &LineKey) -> Option<(&shakmaty::Chess, &Vec<shakmaty::Move>)> {
        let snapshot = self.displayed.as_ref()?;
        let engine = snapshot.engine(&key.engine)?;
        let line = engine.lines.lines().get(key.index)?;
        Some((engine.lines.position(), &line.pv))
    }

    fn play_token(&self, moves: Vec<shakmaty::Move>, cx: &mut gpui::App) {
        self.emit_event(AnalysisEvent::PlayLine { moves }, cx);
    }
}

fn line_score(item: LineRowRef<'_>, language: Language, theme: Theme) -> Stateful<Div> {
    let score_caption = tr!(language, "analysis.stat.score");
    let score = format_score(
        language,
        Some(score_for_position(
            item.line.score,
            item.engine.lines.position(),
        )),
    );
    let score_value = score.clone();
    let score_aria = tr_args!(
        language,
        "analysis.stat.aria",
        "label" => score_caption,
        "value" => score_value
    );
    div()
        .id(SharedString::from(format!(
            "analysis-line-score-{}-{}",
            item.engine.id.as_str(),
            item.index
        )))
        .role(Role::Group)
        .aria_label(score_aria)
        .flex_none()
        .w(px(theme.grow(62.0)))
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .child(score)
}
