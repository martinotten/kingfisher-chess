//! The single-element evaluation chart: pointer, keyboard and hover access.

use std::rc::Rc;

use gpui::{
    Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Role,
    Stateful, canvas, div, prelude::*, px,
};
use kingfisher_app::review_game::{GameReport, MoveReport};
use kingfisher_domain::game_tree::NodeId;

use super::ReviewGameView;
use super::draw_chart::{CHART_HEIGHT, Chances, ChartGeometry, ChartScene, paint_chart};
use super::format_score::format_score;
use super::read_state::ReviewGameState;
use crate::apply_theme::{Checkbox, Theme};
use crate::translate_text::{Language, tr, tr_args};

fn move_label(index: usize, san: &str, side: shakmaty::Color) -> String {
    let number = index / 2 + 1;
    match side {
        shakmaty::Color::White => format!("{number}. {san}"),
        shakmaty::Color::Black => format!("{number}... {san}"),
    }
}

fn point_text(
    language: Language,
    report: &GameReport,
    scene: &ChartScene,
    index: usize,
) -> Option<String> {
    let report_move: &MoveReport = report.moves.get(index)?;
    let label = move_label(index, &report_move.san, report_move.side);
    let chances = scene.chances.as_ref().and_then(|all| *all.get(index)?);
    if let Some(chances) = chances {
        return Some(chances_text(language, &label, chances));
    }
    let score = report.chart.points.get(index).and_then(|point| point.score);
    let score_text = format_score(language, score);
    Some(tr_args!(
        language,
        "review.chart.point",
        "move" => label,
        "score" => score_text
    ))
}

/// The three shares in whole percent, which together make 100.
fn chances_text(language: Language, label: &str, chances: Chances) -> String {
    let white = (chances.white * 100.0).round();
    let draw = ((chances.white + chances.draw) * 100.0).round() - white;
    tr_args!(
        language,
        "review.chart.point_chances",
        "move" => label,
        "white" => format!("{white:.0}"),
        "draw" => format!("{draw:.0}"),
        "black" => format!("{:.0}", 100.0 - white - draw)
    )
}

impl ReviewGameView {
    pub(super) fn render_chart(
        &self,
        state: &ReviewGameState,
        report: &GameReport,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let root = div()
            .id("review-chart-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(section_heading(
                cx,
                "review-chart-heading",
                tr!(language, "review.chart.title"),
            ))
            .when(report.chart.is_wdl_available(), |root| {
                root.child(self.render_chances_choice(language, cx))
            });
        if report.moves.is_empty() {
            return root.child(
                div()
                    .id("review-chart-empty")
                    .role(Role::Status)
                    .aria_label(tr!(language, "review.chart.empty"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "review.chart.empty")),
            );
        }
        let mut scene = ChartScene::from_report(report, state.selected_node, self.chart_hover);
        if self.show_chances && report.chart.is_wdl_available() {
            scene = scene.with_chances(report);
        }
        let (aria, readout) = chart_text(language, report, &scene);
        root.child(chart_area(self, &scene, aria, cx)).child(
            div()
                .id("review-chart-readout")
                .debug_selector(|| "review-chart-readout".to_owned())
                .role(Role::Status)
                .aria_label(readout.clone())
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(readout),
        )
    }

    fn render_chances_choice(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let toggle = cx.listener(|view, shown: &bool, _, cx| {
            view.show_chances = *shown;
            cx.notify();
        });
        Checkbox::new(
            "review-chart-chances",
            tr!(language, "review.chart.chances"),
            self.show_chances,
        )
        .on_toggle(move |shown, window, cx| toggle(&shown, window, cx))
        .render(cx)
    }

    pub(super) fn on_chart_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.chart_index_at(event.position, true) else {
            return;
        };
        self.chart_dragging = true;
        self.chart_drag_index = Some(index);
        self.chart_hover = Some(index);
        self.emit_chart_node(index, cx);
        cx.notify();
    }

    pub(super) fn on_chart_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let index = self.chart_index_at(event.position, self.chart_dragging);
        if self.chart_hover != index {
            self.chart_hover = index;
            cx.notify();
        }
        if self.chart_dragging
            && index.is_some()
            && self.chart_drag_index != index
            && let Some(index) = index
        {
            self.chart_drag_index = Some(index);
            self.emit_chart_node(index, cx);
        }
    }

    pub(super) fn on_chart_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.chart_dragging {
            self.chart_dragging = false;
            self.chart_drag_index = None;
            cx.notify();
        }
    }

    pub(super) fn on_chart_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some((nodes, selected)) = self.chart_targets() else {
            return;
        };
        let count = nodes.len();
        if count == 0 {
            return;
        }
        let current = selected.unwrap_or(0);
        let key = event.keystroke.key.as_str();
        if !matches!(key, "left" | "right" | "home" | "end") {
            return;
        }
        let Some(next) = next_chart_index(key, current, count) else {
            cx.stop_propagation();
            return;
        };
        cx.stop_propagation();
        if selected != Some(next) {
            nodes
                .get(next)
                .copied()
                .into_iter()
                .for_each(|node| self.emit_event(super::ReviewGameEvent::ShowNode(node), cx));
        }
    }

    fn emit_chart_node(&self, index: usize, cx: &mut Context<Self>) {
        self.chart_targets()
            .and_then(|(nodes, _)| nodes.get(index).copied())
            .into_iter()
            .for_each(|node| self.emit_event(super::ReviewGameEvent::ShowNode(node), cx));
    }

    fn chart_targets(&self) -> Option<(Vec<NodeId>, Option<usize>)> {
        let state = self.state.as_ref()?;
        let report = state.snapshot.report.as_ref()?;
        let nodes: Vec<NodeId> = report.moves.iter().map(|item| item.node).collect();
        let selected = report
            .moves
            .iter()
            .position(|item| item.node == state.selected_node);
        Some((nodes, selected))
    }

    pub(super) fn chart_index_at(
        &self,
        position: gpui::Point<gpui::Pixels>,
        clamp: bool,
    ) -> Option<usize> {
        let bounds = (*self.chart_bounds.borrow())?;
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let x = f32::from(position.x - bounds.origin.x);
        let y = f32::from(position.y - bounds.origin.y);
        if !clamp && (x < 0.0 || x > width || y < 0.0 || y > height) {
            return None;
        }
        let count = self.state.as_ref()?.snapshot.report.as_ref()?.moves.len();
        ChartGeometry::new(width).nearest_index(x, count)
    }
}

pub(super) fn next_chart_index(key: &str, current: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match key {
        "left" => Some(current.saturating_sub(1)),
        "right" => (current < last).then_some(current + 1),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

fn chart_text(language: Language, report: &GameReport, scene: &ChartScene) -> (String, String) {
    let selected = scene.selected;
    let aria = selected
        .and_then(|index| point_text(language, report, scene, index))
        .unwrap_or_else(|| tr!(language, "review.chart.none").to_owned());
    let hover = scene.hover;
    let readout = hover
        .and_then(|index| point_text(language, report, scene, index))
        .or_else(|| selected.and_then(|index| point_text(language, report, scene, index)))
        .unwrap_or_else(|| tr!(language, "review.chart.hint").to_owned());
    (aria, readout)
}

fn chart_area(
    view: &ReviewGameView,
    scene: &ChartScene,
    aria: String,
    cx: &mut Context<ReviewGameView>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let bounds_slot = Rc::clone(&view.chart_bounds);
    let scene = Rc::new(scene.clone());
    let numeric = scene.selected.unwrap_or(0) as f64;
    let count = scene.len();
    let paint_scene = Rc::clone(&scene);
    let canvas = canvas(
        move |bounds, _, _| {
            *bounds_slot.borrow_mut() = Some(bounds);
            paint_scene
        },
        move |bounds, scene, window, _| {
            paint_chart(bounds, window, &scene, theme);
        },
    )
    .size_full();
    div()
        .id("review-chart")
        .debug_selector(|| "review-chart".to_owned())
        .role(Role::Slider)
        .aria_label(aria)
        .aria_numeric_value(numeric)
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(count.saturating_sub(1) as f64)
        .relative()
        .w_full()
        .min_w_0()
        .h(px(CHART_HEIGHT))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.background)
        .overflow_hidden()
        .cursor_pointer()
        .key_context("review_chart")
        .track_focus(&view.chart_focus)
        .focus_visible(|style| crate::apply_theme::apply_focus(style, &theme))
        .on_key_down(cx.listener(ReviewGameView::on_chart_key))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(ReviewGameView::on_chart_mouse_down),
        )
        .on_mouse_move(cx.listener(ReviewGameView::on_chart_mouse_move))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(ReviewGameView::on_chart_mouse_up),
        )
        .child(canvas)
}

fn section_heading(
    cx: &mut Context<ReviewGameView>,
    id: &'static str,
    text: &'static str,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(text.to_owned())
        .text_size(px(theme.text.md))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.palette.text)
        .child(text)
}
