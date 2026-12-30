//! Geometry and painting of the single-element evaluation chart.

use gpui::{Bounds, Corners, PathBuilder, Pixels, Point, Window, fill, point, px, size};
use kingfisher_app::review_game::GameReport;
use kingfisher_domain::rate_moves::MoveQuality;

use crate::apply_theme::Theme;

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
}

impl ChartScene {
    pub(super) fn from_report(
        report: &GameReport,
        selected_node: kingfisher_domain::game_tree::NodeId,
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
        let count = report.moves.len();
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
        }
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
        Some(((fraction * (count - 1) as f32).round() as usize).min(count - 1))
    }
}

#[derive(Clone, Copy)]
struct Stroke {
    color: gpui::Rgba,
    width: f32,
}

#[derive(Clone, Copy)]
struct Dot {
    radius: f32,
    color: gpui::Rgba,
}

struct ChartPainter {
    origin: Point<Pixels>,
    geometry: ChartGeometry,
    theme: Theme,
}

impl ChartPainter {
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        point(self.origin.x + px(x), self.origin.y + px(y))
    }

    fn stroke(&self, window: &mut Window, points: &[(f32, f32)], style: Stroke) {
        let Some(&first) = points.first() else {
            return;
        };
        let mut builder = PathBuilder::stroke(px(style.width));
        builder.move_to(self.at(first.0, first.1));
        for &(x, y) in points.iter().skip(1) {
            builder.line_to(self.at(x, y));
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, style.color);
        }
    }

    fn polygon(&self, window: &mut Window, points: &[(f32, f32)], color: gpui::Rgba) {
        let mapped: Vec<Point<Pixels>> = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        let mut builder = PathBuilder::fill();
        builder.add_polygon(&mapped, true);
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }

    fn dot(&self, window: &mut Window, position: (f32, f32), style: Dot) {
        let center = self.at(position.0, position.1);
        let bounds = Bounds::new(
            point(center.x - px(style.radius), center.y - px(style.radius)),
            size(px(style.radius * 2.0), px(style.radius * 2.0)),
        );
        window.paint_quad(fill(bounds, style.color).corner_radii(Corners::all(px(style.radius))));
    }

    fn paint_runs(&self, window: &mut Window, scene: &ChartScene) {
        let count = scene.len();
        let mut run: Vec<(usize, f32)> = Vec::new();
        for (index, sample) in scene.samples.iter().enumerate() {
            match sample.y {
                Some(y) => run.push((index, y)),
                None => {
                    self.paint_run(window, &run, count);
                    run.clear();
                }
            }
        }
        self.paint_run(window, &run, count);
    }

    fn paint_run(&self, window: &mut Window, run: &[(usize, f32)], count: usize) {
        if run.is_empty() {
            return;
        }
        let zero_y = self.geometry.zero_y();
        let accent = self.theme.palette.accent;
        let points: Vec<(f32, f32)> = run
            .iter()
            .map(|&(index, value)| {
                (
                    self.geometry.x_for_index(index, count),
                    self.geometry.y_for_value(value),
                )
            })
            .collect();
        if points.len() == 1
            && let Some(&position) = points.first()
        {
            self.dot(
                window,
                position,
                Dot {
                    radius: 2.0,
                    color: accent,
                },
            );
            return;
        }
        let mut polygon: Vec<(f32, f32)> = run
            .iter()
            .map(|&(index, value)| {
                (
                    self.geometry.x_for_index(index, count),
                    self.geometry.y_for_value(value).min(zero_y),
                )
            })
            .collect();
        let first_x = points.first().map_or(0.0, |point| point.0);
        let last_x = points.last().map_or(0.0, |point| point.0);
        polygon.push((last_x, zero_y));
        polygon.push((first_x, zero_y));
        self.polygon(window, &polygon, accent.opacity(0.25));
        self.stroke(
            window,
            &points,
            Stroke {
                color: accent.opacity(0.9),
                width: 1.5,
            },
        );
    }

    fn paint_phases(&self, window: &mut Window, scene: &ChartScene) {
        if self.geometry.plot_w < 60.0 {
            return;
        }
        let count = scene.len();
        let mut last_x = f32::NEG_INFINITY;
        let top = self.geometry.top;
        let bottom = self.geometry.top + self.geometry.plot_h;
        for &ply in &scene.phases {
            let x = self.geometry.x_for_index(ply, count);
            if x - last_x < 8.0 {
                continue;
            }
            last_x = x;
            let mut builder = PathBuilder::stroke(px(1.0)).dash_array(&[px(4.0), px(4.0)]);
            builder.move_to(self.at(x, top));
            builder.line_to(self.at(x, bottom));
            if let Ok(path) = builder.build() {
                window.paint_path(path, self.theme.palette.border);
            }
        }
    }

    fn paint_marks(&self, window: &mut Window, scene: &ChartScene) {
        let count = scene.len();
        for (index, sample) in scene.samples.iter().enumerate() {
            let Some(y_value) = sample.y else {
                continue;
            };
            let (color, radius) = match sample.quality {
                Some(MoveQuality::Blunder) => (self.theme.palette.danger, 3.5),
                Some(MoveQuality::Mistake) => (self.theme.palette.shape_yellow, 2.7),
                _ => continue,
            };
            let x = self.geometry.x_for_index(index, count);
            let y = self.geometry.y_for_value(y_value);
            self.dot(window, (x, y), Dot { radius, color });
        }
    }

    fn paint_lines(&self, window: &mut Window, scene: &ChartScene) {
        let count = scene.len();
        let zero_y = self.geometry.zero_y();
        let left = self.geometry.left;
        let right = left + self.geometry.plot_w;
        self.stroke(
            window,
            &[(left, zero_y), (right, zero_y)],
            Stroke {
                color: self.theme.palette.border,
                width: 1.0,
            },
        );
        if let Some(hover) = scene.hover.filter(|&index| Some(index) != scene.selected) {
            let x = self.geometry.x_for_index(hover, count);
            let color = self.theme.palette.muted_text.opacity(0.65);
            self.stroke(
                window,
                &[
                    (x, self.geometry.top),
                    (x, self.geometry.top + self.geometry.plot_h),
                ],
                Stroke { color, width: 1.0 },
            );
        }
        if let Some(selected) = scene.selected {
            let x = self.geometry.x_for_index(selected, count);
            self.stroke(
                window,
                &[
                    (x, self.geometry.top),
                    (x, self.geometry.top + self.geometry.plot_h),
                ],
                Stroke {
                    color: self.theme.palette.accent,
                    width: 2.0,
                },
            );
        }
    }
}

pub(super) fn paint_chart(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    scene: &ChartScene,
    theme: Theme,
) {
    let geometry = ChartGeometry::new(f32::from(bounds.size.width));
    let painter = ChartPainter {
        origin: bounds.origin,
        geometry,
        theme,
    };
    painter.paint_phases(window, scene);
    painter.paint_runs(window, scene);
    painter.paint_marks(window, scene);
    painter.paint_lines(window, scene);
}
