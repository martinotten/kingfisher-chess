//! Pure shape construction for the evaluation chart.

use gpui::{Pixels, Point, point, px};
use kingfisher_domain::rate_moves::MoveQuality;

use super::build_chances::push_chances;
use super::{ChartGeometry, ChartScene};

const PHASE_MIN_WIDTH: f32 = 60.0;
const PHASE_GAP: f32 = 8.0;

#[derive(Clone, Copy)]
pub(super) struct ChartFrame {
    pub(super) geometry: ChartGeometry,
    pub(super) origin: Point<Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChartInk {
    Accent,
    AccentFill,
    /// Where the board is.
    Current,
    Border,
    Hover,
    Danger,
    Yellow,
    White,
    Draw,
    Black,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChartShape {
    Stroke {
        points: Vec<Point<Pixels>>,
        width: f32,
        ink: ChartInk,
    },
    Dashed {
        points: Vec<Point<Pixels>>,
        ink: ChartInk,
    },
    Fill {
        points: Vec<Point<Pixels>>,
        ink: ChartInk,
    },
    Dot {
        center: Point<Pixels>,
        radius: f32,
        ink: ChartInk,
    },
}

pub(super) fn absolute(origin: Point<Pixels>, x: f32, y: f32) -> Point<Pixels> {
    point(origin.x + px(x), origin.y + px(y))
}

pub(crate) fn chart_shapes(
    scene: &ChartScene,
    geometry: ChartGeometry,
    origin: Point<Pixels>,
) -> Vec<ChartShape> {
    let frame = ChartFrame { geometry, origin };
    let mut shapes = Vec::new();
    if let Some(chances) = &scene.chances {
        push_chances(&mut shapes, chances, frame);
        push_phases(&mut shapes, scene, frame);
    } else {
        push_phases(&mut shapes, scene, frame);
        push_runs(&mut shapes, scene, frame);
        push_marks(&mut shapes, scene, frame);
    }
    push_lines(&mut shapes, scene, frame);
    shapes
}

fn push_phases(shapes: &mut Vec<ChartShape>, scene: &ChartScene, frame: ChartFrame) {
    let geometry = frame.geometry;
    if geometry.plot_w < PHASE_MIN_WIDTH {
        return;
    }
    let count = scene.len();
    let mut last_x = f32::NEG_INFINITY;
    let top = geometry.top;
    let bottom = geometry.top + geometry.plot_h;
    for &ply in &scene.phases {
        let x = geometry.x_for_index(ply, count);
        if x - last_x < PHASE_GAP {
            continue;
        }
        last_x = x;
        shapes.push(ChartShape::Dashed {
            points: vec![
                absolute(frame.origin, x, top),
                absolute(frame.origin, x, bottom),
            ],
            ink: ChartInk::Border,
        });
    }
}

fn push_runs(shapes: &mut Vec<ChartShape>, scene: &ChartScene, frame: ChartFrame) {
    let count = scene.len();
    let mut run: Vec<(usize, f32)> = Vec::new();
    for (index, sample) in scene.samples.iter().enumerate() {
        match sample.y {
            Some(y) => run.push((index, y)),
            None => {
                push_run(shapes, &run, count, frame);
                run.clear();
            }
        }
    }
    push_run(shapes, &run, count, frame);
}

fn push_run(shapes: &mut Vec<ChartShape>, run: &[(usize, f32)], count: usize, frame: ChartFrame) {
    if run.is_empty() {
        return;
    }
    let geometry = frame.geometry;
    let points: Vec<Point<Pixels>> = run
        .iter()
        .map(|&(index, value)| {
            absolute(
                frame.origin,
                geometry.x_for_index(index, count),
                geometry.y_for_value(value),
            )
        })
        .collect();
    if let Some(dot) = single_dot(&points) {
        shapes.push(dot);
        return;
    }
    let zero_y = geometry.zero_y();
    let mut polygon: Vec<Point<Pixels>> = run
        .iter()
        .map(|&(index, value)| {
            absolute(
                frame.origin,
                geometry.x_for_index(index, count),
                geometry.y_for_value(value).min(zero_y),
            )
        })
        .collect();
    let first_x = run.first().map_or(geometry.left, |&(index, _)| {
        geometry.x_for_index(index, count)
    });
    let last_x = run.last().map_or(geometry.left, |&(index, _)| {
        geometry.x_for_index(index, count)
    });
    polygon.push(absolute(frame.origin, last_x, zero_y));
    polygon.push(absolute(frame.origin, first_x, zero_y));
    shapes.push(ChartShape::Fill {
        points: polygon,
        ink: ChartInk::AccentFill,
    });
    shapes.push(ChartShape::Stroke {
        points,
        width: 1.5,
        ink: ChartInk::Accent,
    });
}

fn single_dot(points: &[Point<Pixels>]) -> Option<ChartShape> {
    match points {
        [center] => Some(ChartShape::Dot {
            center: *center,
            radius: 2.0,
            ink: ChartInk::Accent,
        }),
        _ => None,
    }
}

fn push_marks(shapes: &mut Vec<ChartShape>, scene: &ChartScene, frame: ChartFrame) {
    let count = scene.len();
    for (index, sample) in scene.samples.iter().enumerate() {
        let Some(y_value) = sample.y else {
            continue;
        };
        let (radius, ink) = match sample.quality {
            Some(MoveQuality::Blunder) => (3.5, ChartInk::Danger),
            Some(MoveQuality::Mistake) => (2.7, ChartInk::Yellow),
            _ => continue,
        };
        shapes.push(ChartShape::Dot {
            center: absolute(
                frame.origin,
                frame.geometry.x_for_index(index, count),
                frame.geometry.y_for_value(y_value),
            ),
            radius,
            ink,
        });
    }
}

fn push_lines(shapes: &mut Vec<ChartShape>, scene: &ChartScene, frame: ChartFrame) {
    let geometry = frame.geometry;
    let count = scene.len();
    let zero_y = geometry.zero_y();
    let left = geometry.left;
    let right = left + geometry.plot_w;
    shapes.push(ChartShape::Stroke {
        points: vec![
            absolute(frame.origin, left, zero_y),
            absolute(frame.origin, right, zero_y),
        ],
        width: 1.0,
        ink: ChartInk::Border,
    });
    if let Some(hover) = scene.hover.filter(|&index| Some(index) != scene.selected) {
        let x = geometry.x_for_index(hover, count);
        shapes.push(ChartShape::Stroke {
            points: vec![
                absolute(frame.origin, x, geometry.top),
                absolute(frame.origin, x, geometry.top + geometry.plot_h),
            ],
            width: 1.0,
            ink: ChartInk::Hover,
        });
    }
    if let Some(selected) = scene.selected {
        let x = geometry.x_for_index(selected, count);
        shapes.push(ChartShape::Stroke {
            points: vec![
                absolute(frame.origin, x, geometry.top),
                absolute(frame.origin, x, geometry.top + geometry.plot_h),
            ],
            width: 2.0,
            ink: ChartInk::Current,
        });
    }
}
