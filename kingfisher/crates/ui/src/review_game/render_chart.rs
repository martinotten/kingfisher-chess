//! Scrollable evaluation chart with clickable move points and a current-move mark.

use gpui::{Context, Div, KeyDownEvent, Role, Stateful, div, prelude::*, px};
use kingfisher_app::review_game::GameReport;

use super::ReviewGameView;
use super::format_score::format_score;
use super::read_state::ReviewGameState;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

pub(super) const CHART_COLUMN_WIDTH: f32 = 8.0;
pub(super) const CHART_HEIGHT: f32 = 140.0;
const DOT_SIZE: f32 = 6.0;

fn is_activation(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
        && !event.keystroke.modifiers.modified()
}

fn move_label(index: usize, san: &str, side: shakmaty::Color) -> String {
    let number = index / 2 + 1;
    match side {
        shakmaty::Color::White => format!("{number}. {san}"),
        shakmaty::Color::Black => format!("{number}... {san}"),
    }
}

fn y_fraction(y_value: Option<f64>) -> Option<f32> {
    let value = y_value?;
    if !value.is_finite() {
        return None;
    }
    Some((1.0 - value.clamp(-1.0, 1.0) as f32) / 2.0)
}

struct PointData<'a> {
    index: usize,
    report_move: &'a kingfisher_app::review_game::MoveReport,
    score: Option<kingfisher_domain::position_score::Score>,
    y_value: Option<f64>,
    selected: bool,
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
            ));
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
        let count = report.moves.len();
        let width = count as f32 * CHART_COLUMN_WIDTH;
        let mut track = chart_track(width);
        for (index, report_move) in report.moves.iter().enumerate() {
            let point = report.chart.points.get(index);
            track = track.child(self.render_point(
                &PointData {
                    index,
                    report_move,
                    score: point.and_then(|point| point.score),
                    y_value: point.and_then(|point| point.y_value),
                    selected: state.selected_node == report_move.node,
                },
                cx,
            ));
        }
        root.child(chart_hint(language, theme))
            .child(chart_scroll(track))
    }

    fn render_point(&self, data: &PointData<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let label = move_label(data.index, &data.report_move.san, data.report_move.side);
        let score_text = format_score(language, data.score);
        let aria = tr_args!(
            language,
            "review.chart.point",
            "move" => label,
            "score" => score_text
        );
        let node = data.report_move.node;
        let debug_id = format!("review-chart-point-{}", data.index);
        let point = point_root(
            cx,
            PointChrome {
                debug_id,
                aria,
                selected: data.selected,
                node,
            },
        )
        .child(
            div()
                .absolute()
                .top(px(CHART_HEIGHT / 2.0))
                .left(px(0.0))
                .right(px(0.0))
                .h(px(1.0))
                .bg(theme.palette.border),
        );
        let point = match y_fraction(data.y_value) {
            Some(fraction) => point.child(marker(
                data.index,
                fraction * CHART_HEIGHT,
                data.selected,
                theme,
            )),
            None => point,
        };
        if data.selected {
            selected_point(point, theme)
        } else {
            point
        }
    }
}

fn selected_point(point: Stateful<Div>, theme: Theme) -> Stateful<Div> {
    point.bg(theme.palette.selection.opacity(0.14)).child(
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .h(px(2.0))
            .bg(theme.palette.accent),
    )
}

fn chart_track(width: f32) -> Stateful<Div> {
    div()
        .id("review-chart-track")
        .debug_selector(|| "review-chart-track".to_owned())
        .relative()
        .flex()
        .flex_row()
        .h(px(CHART_HEIGHT))
        .w_full()
        .min_w(px(width))
        .flex_none()
}

fn chart_hint(language: Language, theme: Theme) -> Stateful<Div> {
    let hint = tr!(language, "review.chart.hint");
    div()
        .id("review-chart-hint")
        .role(Role::Status)
        .aria_label(hint)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(tr!(language, "review.chart.hint"))
}

fn chart_scroll(child: Stateful<Div>) -> Stateful<Div> {
    div()
        .id("review-chart-scroll")
        .debug_selector(|| "review-chart-scroll".to_owned())
        .w_full()
        .min_w_0()
        .overflow_x_scroll()
        .child(child)
}

struct PointChrome {
    debug_id: String,
    aria: String,
    selected: bool,
    node: kingfisher_domain::game_tree::NodeId,
}

fn point_root(cx: &mut Context<ReviewGameView>, chrome: PointChrome) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let PointChrome {
        debug_id,
        aria,
        selected,
        node,
    } = chrome;
    let id = debug_id.clone();
    div()
        .id(id)
        .debug_selector(move || debug_id)
        .role(Role::Button)
        .aria_label(aria)
        .aria_selected(selected)
        .relative()
        .flex_1()
        .min_w(px(CHART_COLUMN_WIDTH))
        .h(px(CHART_HEIGHT))
        .tab_index(0)
        .cursor_pointer()
        .focus(|style| crate::apply_theme::apply_focus(style, &theme))
        .on_click(cx.listener(move |view, _, _, cx| {
            view.emit_event(super::ReviewGameEvent::ShowNode(node), cx);
        }))
        .on_key_down(cx.listener(move |view, event, _, cx| {
            if is_activation(event) {
                cx.stop_propagation();
                view.emit_event(super::ReviewGameEvent::ShowNode(node), cx);
            }
        }))
}

fn marker(index: usize, top: f32, selected: bool, theme: Theme) -> Stateful<Div> {
    let center = CHART_HEIGHT / 2.0;
    let upper = top.min(center);
    let height = (top - center).abs();
    let color = if selected {
        theme.palette.accent
    } else {
        theme.palette.text
    };
    let dot_top = (top - DOT_SIZE / 2.0).clamp(0.0, CHART_HEIGHT - DOT_SIZE);
    div()
        .id(format!("review-chart-marker-{index}"))
        .absolute()
        .top(px(upper))
        .left(px(0.0))
        .right(px(0.0))
        .flex()
        .justify_center()
        .h(px(height.max(1.0)))
        .child(
            div()
                .relative()
                .w(px(2.0))
                .h_full()
                .bg(color.opacity(0.65))
                .child(
                    div()
                        .absolute()
                        .top(px(dot_top - upper))
                        .left(px(-(DOT_SIZE - 2.0) / 2.0))
                        .size(px(DOT_SIZE))
                        .rounded(px(DOT_SIZE / 2.0))
                        .bg(color),
                ),
        )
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
