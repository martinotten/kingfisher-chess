//! Stacked areas for how likely a win, a draw and a loss are after each move.

use gpui::{Pixels, Point};
use kingfisher_domain::position_score::Wdl;

use super::build_shapes::{ChartFrame, ChartInk, ChartShape, absolute};

/// Half the width of the column that stands for a move without neighbours.
const COLUMN_HALF: f32 = 2.0;

/// Shares of `0..=1`; the rest are wins of Black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Chances {
    pub(crate) white: f32,
    pub(crate) draw: f32,
}

impl Chances {
    /// The shares, unless the engine gave none.
    pub(crate) fn of(wdl: Wdl) -> Option<Self> {
        let total = f32::from(wdl.win) + f32::from(wdl.draw) + f32::from(wdl.loss);
        (total > 0.0).then(|| Self {
            white: f32::from(wdl.win) / total,
            draw: f32::from(wdl.draw) / total,
        })
    }
}

/// Fills one area per result, with a gap where moves have no chances.
pub(super) fn push_chances(
    shapes: &mut Vec<ChartShape>,
    chances: &[Option<Chances>],
    frame: ChartFrame,
) {
    let count = chances.len();
    let mut start = 0;
    for run in chances.split(Option::is_none) {
        let mut columns: Vec<(f32, Chances)> = (start..)
            .zip(run.iter().flatten())
            .map(|(index, &chances)| (frame.geometry.x_for_index(index, count), chances))
            .collect();
        start += run.len() + 1;
        if let [(x, only)] = columns[..] {
            columns = vec![(x - COLUMN_HALF, only), (x + COLUMN_HALF, only)];
        }
        if !columns.is_empty() {
            push_areas(shapes, &columns, frame);
        }
    }
}

fn push_areas(shapes: &mut Vec<ChartShape>, columns: &[(f32, Chances)], frame: ChartFrame) {
    let floor = edge(columns, frame, |_| 0.0);
    let white = edge(columns, frame, |chances| chances.white);
    let draw = edge(columns, frame, |chances| chances.white + chances.draw);
    let ceiling = edge(columns, frame, |_| 1.0);
    for (upper, lower, ink) in [
        (&white, &floor, ChartInk::White),
        (&draw, &white, ChartInk::Draw),
        (&ceiling, &draw, ChartInk::Black),
    ] {
        let points = upper.iter().chain(lower.iter().rev()).copied().collect();
        shapes.push(ChartShape::Fill { points, ink });
    }
}

/// The line at the height of one share, from the bottom of the chart.
fn edge(
    columns: &[(f32, Chances)],
    frame: ChartFrame,
    share: impl Fn(Chances) -> f32,
) -> Vec<Point<Pixels>> {
    columns
        .iter()
        .map(|&(x, chances)| {
            let y = frame.geometry.y_for_value(share(chances) * 2.0 - 1.0);
            absolute(frame.origin, x, y)
        })
        .collect()
}
