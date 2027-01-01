//! One engine card: name, switch, state, fixed stats and reserved line slots.

use gpui::{
    Context, Div, KeyDownEvent, Rgba, Role, SharedString, Stateful, Toggled, Window, div,
    prelude::*, px,
};
use kingfisher_app::analyse_position::{EngineAnalysis, EngineStatus, ShownLines};

use kingfisher_domain::position_score::Wdl;

use super::format_score::{format_score, format_speed, score_for_position};

use super::{AnalysisEvent, AnalysisView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, format_number, tr, tr_args};

const STATE_WIDTH: f32 = 88.0;
const SCORE_WIDTH: f32 = 76.0;
const DEPTH_WIDTH: f32 = 58.0;
const SPEED_WIDTH: f32 = 84.0;
const CHANCES_WIDTH: f32 = 72.0;

/// The five visible states of an engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EngineState {
    /// Turned off.
    Off,
    /// Starting or waiting for the first lines.
    Loading,
    /// Searching with lines already shown.
    Thinking,
    /// Search finished or no moves exist.
    Done,
    /// Failed and waiting to be turned on again.
    Failed,
}

/// Derives the visible state of an engine.
pub(crate) fn engine_state(engine: &EngineAnalysis) -> EngineState {
    if !engine.enabled {
        return EngineState::Off;
    }
    match &engine.status {
        EngineStatus::Failed(_) => EngineState::Failed,
        EngineStatus::Off => EngineState::Off,
        EngineStatus::Starting => EngineState::Loading,
        EngineStatus::Finished => EngineState::Done,
        EngineStatus::Running => running_state(engine),
    }
}

fn running_state(engine: &EngineAnalysis) -> EngineState {
    if matches!(engine.lines, ShownLines::NoLegalMoves { .. }) {
        EngineState::Done
    } else if engine.lines.lines().is_empty() {
        EngineState::Loading
    } else {
        EngineState::Thinking
    }
}

fn state_label(state: EngineState, language: Language) -> &'static str {
    match state {
        EngineState::Off => tr!(language, "analysis.state.off"),
        EngineState::Loading => tr!(language, "analysis.state.loading"),
        EngineState::Thinking => tr!(language, "analysis.state.thinking"),
        EngineState::Done => tr!(language, "analysis.state.done"),
        EngineState::Failed => tr!(language, "analysis.state.failed"),
    }
}

fn state_colors(state: EngineState, theme: Theme) -> (Rgba, Rgba) {
    match state {
        EngineState::Off => (theme.palette.panel_hover, theme.palette.muted_text),
        EngineState::Loading => (theme.palette.panel_hover, theme.palette.accent_foreground),
        EngineState::Thinking => (theme.palette.selection, theme.palette.selection_text),
        EngineState::Done => (theme.palette.success_surface, theme.palette.success),
        EngineState::Failed => (theme.palette.danger_surface, theme.palette.danger),
    }
}

struct StatBlock {
    caption: &'static str,
    value: String,
    aria: String,
    width: f32,
}

fn stat_block(block: StatBlock, theme: Theme) -> Stateful<Div> {
    let debug_id = format!("analysis-stat-{}", block.width as u32);
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::Group)
        .aria_label(block.aria)
        .flex()
        .flex_col()
        .flex_none()
        .min_w(px(theme.grow(block.width)))
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .whitespace_nowrap()
                .child(block.caption),
        )
        .child(
            div()
                .truncate()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(block.value),
        )
}

fn make_stat(language: Language, caption: &'static str, value: String, width: f32) -> StatBlock {
    let value_for_aria = value.clone();
    let aria = tr_args!(
        language,
        "analysis.stat.aria",
        "label" => caption,
        "value" => value_for_aria
    );
    StatBlock {
        caption,
        value,
        aria,
        width,
    }
}

/// How the engine expects the game to end, from White's side like the score.
fn chances_stat(language: Language, wdl: Wdl) -> StatBlock {
    let total = f64::from(wdl.win) + f64::from(wdl.draw) + f64::from(wdl.loss);
    let percent = |part: u16| {
        let share = f64::from(part) * 100.0 / total.max(1.0);
        format_number(language, share, 0)
    };
    let [win, draw, loss] = [wdl.win, wdl.draw, wdl.loss].map(percent);
    StatBlock {
        caption: tr!(language, "analysis.stat.chances"),
        value: tr_args!(
            language,
            "analysis.chances.value",
            "win" => win,
            "draw" => draw,
            "loss" => loss
        ),
        aria: tr_args!(
            language,
            "analysis.chances.aria",
            "win" => win,
            "draw" => draw,
            "loss" => loss
        ),
        width: CHANCES_WIDTH,
    }
}

pub(super) fn is_activation(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
        && !event.keystroke.modifiers.modified()
}

impl AnalysisView {
    pub(crate) fn render_engine_card(
        &mut self,
        engine: &EngineAnalysis,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let state = engine_state(engine);
        let name_arg = engine.name.clone();
        let aria = tr_args!(language, "analysis.engine.label", "engine" => name_arg);
        let card_id = format!("analysis-engine-{}", engine.id.as_str());
        let debug_id = card_id.clone();
        let name = engine.name.clone();
        div()
            .id(card_id)
            .debug_selector(move || debug_id)
            .role(Role::Group)
            .aria_label(aria)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.background)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .min_w_0()
                    .child(self.render_switch(engine, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(theme.text.md))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.palette.text)
                            .child(name),
                    )
                    .child(self.render_state_badge(state, cx)),
            )
            .child(self.render_stats(engine, cx))
            .child(self.render_lines(engine, window, cx))
    }

    fn render_switch(&self, engine: &EngineAnalysis, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let enabled = engine.enabled;
        let next = !enabled;
        let id = engine.id.clone();
        let id_key = id.clone();
        let switch_name = engine.name.clone();
        let label = tr_args!(language, "analysis.engine.switch", "engine" => switch_name);
        let debug_id = format!("analysis-switch-{}", engine.id.as_str());
        let (track, knob) = if enabled {
            (theme.palette.accent, theme.palette.accent_text)
        } else {
            (theme.palette.border, theme.palette.panel)
        };
        div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(Role::Switch)
            .aria_label(label)
            .aria_toggled(if enabled {
                Toggled::True
            } else {
                Toggled::False
            })
            .tab_index(0)
            .flex()
            .items_center()
            .flex_none()
            .w(px(36.0))
            .h(px(22.0))
            .px(px(3.0))
            .rounded(px(theme.radius.full))
            .bg(track)
            .cursor_pointer()
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .when(enabled, |switch| switch.justify_end())
            .on_click(cx.listener(move |view, _, _, cx| {
                view.toggle_engine(id.clone(), next, cx);
            }))
            .on_key_down(cx.listener(move |view, event, _, cx| {
                view.key_switch(&id_key, event, cx);
            }))
            .child(div().size(px(16.0)).rounded(px(theme.radius.full)).bg(knob))
    }

    fn key_switch(
        &mut self,
        id: &kingfisher_app::run_engine::EngineId,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        if !is_activation(event) {
            return;
        }
        let enabled = self
            .displayed
            .as_ref()
            .and_then(|snapshot| snapshot.engine(id))
            .is_some_and(|engine| engine.enabled);
        self.toggle_engine(id.clone(), !enabled, cx);
    }

    fn render_state_badge(&self, state: EngineState, cx: &Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let label = state_label(state, language);
        let (background, foreground) = state_colors(state, theme);
        div()
            .id("analysis-state-badge")
            .role(Role::Status)
            .aria_label(label)
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .w(px(theme.grow(STATE_WIDTH)))
            .h(px(theme.grow(24.0)))
            .rounded(px(theme.radius.xs))
            .bg(background)
            .text_size(px(theme.text.xs))
            .text_color(foreground)
            .child(label)
    }

    fn render_stats(&self, engine: &EngineAnalysis, cx: &Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let best = engine.lines.lines().first();
        let score_caption = tr!(language, "analysis.stat.score");
        let depth_caption = tr!(language, "analysis.stat.depth");
        let speed_caption = tr!(language, "analysis.stat.speed");
        let score = format_score(
            language,
            best.map(|line| score_for_position(line.score, engine.lines.position())),
        );
        let depth = best.map_or_else(|| "—".to_owned(), |line| line.depth.to_string());
        let speed = best.map_or_else(|| "—".to_owned(), |line| format_speed(language, line.nps));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(stat_block(
                make_stat(language, score_caption, score, SCORE_WIDTH),
                theme,
            ))
            .child(stat_block(
                make_stat(language, depth_caption, depth, DEPTH_WIDTH),
                theme,
            ))
            .child(stat_block(
                make_stat(language, speed_caption, speed, SPEED_WIDTH),
                theme,
            ))
            .children(
                best.and_then(|line| line.wdl)
                    .map(|wdl| stat_block(chances_stat(language, wdl), theme)),
            )
            .child(div().flex_1())
            .child(self.render_copy_log(engine, cx))
    }
}

impl AnalysisView {
    fn render_copy_log(&self, engine: &EngineAnalysis, cx: &Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        let id = format!("analysis-copy-log-{}", engine.id.as_str());
        let label = tr!(language, "analysis.log.copy");
        let engine = engine.id.clone();
        Button::new(id, label, ButtonKind::Quiet)
            .hint(tr!(language, "analysis.log.hint"))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit_event(AnalysisEvent::CopyLog(engine.clone()), cx);
            }))
            .render(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_states_use_distinct_semantic_colours() {
        let theme = Theme::default();
        assert_eq!(
            state_colors(EngineState::Off, theme),
            (theme.palette.panel_hover, theme.palette.muted_text)
        );
        assert_eq!(
            state_colors(EngineState::Thinking, theme),
            (theme.palette.selection, theme.palette.selection_text)
        );
        assert_eq!(
            state_colors(EngineState::Failed, theme),
            (theme.palette.danger_surface, theme.palette.danger)
        );
        assert_ne!(
            state_colors(EngineState::Off, theme),
            (gpui::Rgba::default(), gpui::Rgba::default())
        );
    }
}
