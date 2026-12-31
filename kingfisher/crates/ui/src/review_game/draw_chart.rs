//! Geometry, shapes and painting of the single-element evaluation chart.

use gpui::{Bounds, Corners, PathBuilder, Pixels, Window, fill, point, px, size};
use kingfisher_app::review_game::GameReport;
use kingfisher_domain::game_tree::NodeId;
use kingfisher_domain::rate_moves::MoveQuality;

use crate::apply_theme::Theme;

mod build_chances;
mod build_shapes;

pub(super) use self::build_chances::Chances;
pub(super) use self::build_shapes::{ChartInk, ChartShape, chart_shapes};

pub(super) const CHART_HEIGHT: f32 = 112.0;
const CHART_PAD_X: f32 = 6.0;
const CHART_PAD_Y: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ChartSample {
    pub(super) y: Option<f32>,
    pub(super) quality: Option<MoveQuality>,
}

#[derive(Clone, Debug)]
pub(super) struct ChartScene {
    pub(super) samples: Vec<ChartSample>,
    pub(super) phases: Vec<usize>,
    pub(super) selected: Option<usize>,
    pub(super) hover: Option<usize>,
    /// How likely each result is after each move, shown instead of the evaluation.
    pub(super) chances: Option<Vec<Option<Chances>>>,
}

impl ChartScene {
    pub(super) fn from_report(
        report: &GameReport,
        selected_node: NodeId,
        hover: Option<usize>,
    ) -> Self {
        let samples: Vec<ChartSample> = report
            .moves
            .iter()
            .enumerate()
            .map(|(index, report_move)| {
                let y = report
                    .chart
                    .points
                    .get(index)
                    .and_then(|point| point.y_value)
                    .filter(|value| value.is_finite())
                    .map(|value| value.clamp(-1.0, 1.0) as f32);
                ChartSample {
                    y,
                    quality: report_move.quality,
                }
            })
            .collect();
        let count = samples.len();
        let phases = report
            .chart
            .phases
            .markers()
            .into_iter()
            .map(|marker| marker.ply)
            .filter(|&ply| ply < count)
            .collect();
        let selected = report
            .moves
            .iter()
            .position(|report_move| report_move.node == selected_node);
        let hover = hover.filter(|&index| index < count);
        Self {
            samples,
            phases,
            selected,
            hover,
            chances: None,
        }
    }

    /// Shows how likely each result is instead of the evaluation.
    pub(super) fn with_chances(mut self, report: &GameReport) -> Self {
        let points = report.chart.points.iter();
        self.chances = Some(points.map(|point| Chances::of(point.wdl?)).collect());
        self
    }

    pub(super) fn len(&self) -> usize {
        self.samples.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ChartGeometry {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) plot_w: f32,
    pub(super) plot_h: f32,
}

impl ChartGeometry {
    pub(super) fn new(width: f32) -> Self {
        let width = width.max(1.0);
        Self {
            left: CHART_PAD_X,
            top: CHART_PAD_Y,
            plot_w: (width - CHART_PAD_X * 2.0).max(1.0),
            plot_h: (CHART_HEIGHT - CHART_PAD_Y * 2.0).max(1.0),
        }
    }

    pub(super) fn x_for_index(&self, index: usize, count: usize) -> f32 {
        if count <= 1 {
            return self.left + self.plot_w / 2.0;
        }
        let fraction = index as f32 / (count - 1) as f32;
        self.left + fraction * self.plot_w
    }

    pub(super) fn y_for_value(&self, value: f32) -> f32 {
        self.top + (1.0 - value) * 0.5 * self.plot_h
    }

    pub(super) fn zero_y(&self) -> f32 {
        self.y_for_value(0.0)
    }

    pub(super) fn nearest_index(&self, x: f32, count: usize) -> Option<usize> {
        if count == 0 || !x.is_finite() {
            return None;
        }
        if count == 1 {
            return Some(0);
        }
        let fraction = ((x - self.left) / self.plot_w).clamp(0.0, 1.0);
        Some((fraction * (count - 1) as f32).round() as usize)
    }
}

pub(super) fn paint_chart(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    scene: &ChartScene,
    theme: Theme,
) {
    let geometry = ChartGeometry::new(f32::from(bounds.size.width));
    for shape in chart_shapes(scene, geometry, bounds.origin) {
        paint_shape(window, &shape, theme);
    }
}

fn ink_color(theme: Theme, ink: ChartInk) -> gpui::Rgba {
    match ink {
        ChartInk::Accent => theme.palette.accent_foreground,
        ChartInk::AccentFill => theme.palette.accent.opacity(0.25),
        ChartInk::Current => theme.palette.current,
        ChartInk::Border => theme.palette.border,
        ChartInk::Hover => theme.palette.muted_text.opacity(0.65),
        ChartInk::Danger => theme.palette.danger,
        ChartInk::Yellow => theme.palette.shape_yellow,
        ChartInk::White => theme.palette.result_white,
        ChartInk::Draw => theme.palette.result_draw,
        ChartInk::Black => theme.palette.result_black,
    }
}

fn paint_shape(window: &mut Window, shape: &ChartShape, theme: Theme) {
    match shape {
        ChartShape::Stroke { points, width, ink } => {
            let mut builder = PathBuilder::stroke(px(*width));
            if let Some((&first, rest)) = points.split_first() {
                builder.move_to(first);
                for &point in rest {
                    builder.line_to(point);
                }
            }
            let color = ink_color(theme, *ink);
            drop(builder.build().map(|path| window.paint_path(path, color)));
        }
        ChartShape::Dashed { points, ink } => {
            let mut builder = PathBuilder::stroke(px(1.0)).dash_array(&[px(4.0), px(4.0)]);
            if let Some((&first, rest)) = points.split_first() {
                builder.move_to(first);
                for &point in rest {
                    builder.line_to(point);
                }
            }
            let color = ink_color(theme, *ink);
            drop(builder.build().map(|path| window.paint_path(path, color)));
        }
        ChartShape::Fill { points, ink } => {
            let mut builder = PathBuilder::fill();
            builder.add_polygon(points, true);
            let color = ink_color(theme, *ink);
            drop(builder.build().map(|path| window.paint_path(path, color)));
        }
        ChartShape::Dot {
            center,
            radius,
            ink,
        } => {
            let bounds = Bounds::new(
                point(center.x - px(*radius), center.y - px(*radius)),
                size(px(*radius * 2.0), px(*radius * 2.0)),
            );
            window.paint_quad(
                fill(bounds, ink_color(theme, *ink)).corner_radii(Corners::all(px(*radius))),
            );
        }
    }
}
