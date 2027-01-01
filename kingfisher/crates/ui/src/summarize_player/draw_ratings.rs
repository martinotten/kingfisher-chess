//! Geometry and painting of the rating curve.

use gpui::{Bounds, Path, PathBuilder, Pixels, Point, point, px};
use kingfisher_app::summarize_player::RatingPoint;

/// The curve is a line through at most this many points.
const MOST_POINTS: usize = 300;
/// Room for the width of the line at the edges.
const PADDING: f32 = 2.0;

/// Ratings placed between 0 and 1 on both axes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RatingCurve {
    points: Vec<(f32, f32)>,
    years: [i32; 2],
    range: [u16; 2],
}

impl RatingCurve {
    /// The curve through `ratings`, or nothing when they are a single moment.
    pub(super) fn new(ratings: &[RatingPoint]) -> Option<Self> {
        let (first, last) = (ratings.first()?, ratings.last()?);
        let (start, span) = (day_number(first.date), days_between(first, last)?);
        let ratings_only = || ratings.iter().map(|point| point.rating);
        let (low, high) = (ratings_only().min()?, ratings_only().max()?);
        let height = f32::from((high - low).max(1));
        let step = ratings.len().div_ceil(MOST_POINTS);
        // Counted from the end, so the latest rating is always there.
        let mut points: Vec<_> = ratings
            .iter()
            .rev()
            .step_by(step)
            .map(|point| {
                let x = (day_number(point.date) - start) as f32 / span;
                (x, f32::from(point.rating - low) / height)
            })
            .collect();
        points.reverse();
        Some(Self {
            points,
            years: [first.date / 10_000, last.date / 10_000],
            range: [low, high],
        })
    }

    pub(super) fn years(&self) -> [i32; 2] {
        self.years
    }

    pub(super) fn rating_range(&self) -> [u16; 2] {
        self.range
    }

    fn place(&self, bounds: Bounds<Pixels>) -> Vec<Point<Pixels>> {
        let inner = bounds.dilate(px(-PADDING));
        let place = |&(x, y): &(f32, f32)| {
            point(
                inner.left() + inner.size.width * x,
                inner.bottom() - inner.size.height * y,
            )
        };
        self.points.iter().map(place).collect()
    }
}

/// Days in a calendar with equal months, which is exact enough for a curve.
fn day_number(date: i32) -> i32 {
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    year * 372 + (month - 1).max(0) * 31 + (day - 1).max(0)
}

fn days_between(first: &RatingPoint, last: &RatingPoint) -> Option<f32> {
    let days = day_number(last.date) - day_number(first.date);
    (days > 0).then_some(days as f32)
}

/// The line of `curve` within `bounds`.
pub(super) fn curve_line(curve: &RatingCurve, bounds: Bounds<Pixels>) -> Option<Path> {
    let mut line = PathBuilder::stroke(px(1.5));
    let points = curve.place(bounds);
    let (&first, rest) = points.split_first()?;
    line.move_to(first);
    for &point in rest {
        line.line_to(point);
    }
    line.build().ok()
}

#[cfg(test)]
mod tests {
    use gpui::{Size, size};

    use super::*;

    fn at(date: i32, rating: u16) -> RatingPoint {
        RatingPoint { date, rating }
    }

    #[test]
    fn a_curve_spans_its_days_and_ratings() {
        let curve = RatingCurve::new(&[
            at(20_230_101, 2000),
            at(20_230_701, 2100),
            at(20_240_101, 2050),
        ])
        .unwrap();
        assert_eq!(curve.points, [(0.0, 0.0), (0.5, 1.0), (1.0, 0.5)]);
        assert_eq!(curve.years(), [2023, 2024]);
        assert_eq!(curve.rating_range(), [2000, 2100]);
        let area: Size<Pixels> = size(px(104.0), px(54.0));
        let placed = curve.place(Bounds::new(point(px(10.0), px(20.0)), area));
        assert_eq!(
            placed,
            [
                point(px(12.0), px(72.0)),
                point(px(62.0), px(22.0)),
                point(px(112.0), px(47.0)),
            ]
        );
    }

    #[test]
    fn a_curve_is_drawn_as_a_line() {
        let curve = RatingCurve::new(&[at(20_230_101, 2000), at(20_240_101, 2100)]).unwrap();
        let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(104.0), px(54.0)));
        assert!(curve_line(&curve, bounds).is_some());
    }

    #[test]
    fn a_single_day_is_no_curve_but_an_even_rating_is() {
        assert_eq!(RatingCurve::new(&[]), None);
        assert_eq!(RatingCurve::new(&[at(20_230_101, 2000)]), None);
        // Only the year is known, which stands for its first day.
        let same_day = [at(20_230_000, 1990), at(20_230_101, 2000)];
        assert_eq!(RatingCurve::new(&same_day), None);
        let even = RatingCurve::new(&[at(20_230_101, 2000), at(20_230_102, 2000)]).unwrap();
        assert_eq!(even.points, [(0.0, 0.0), (1.0, 0.0)]);
    }

    #[test]
    fn a_long_career_is_thinned_out_up_to_its_latest_rating() {
        let many: Vec<_> = (0..700)
            .map(|index| at((1300 + index) * 10_000 + 101, 2000))
            .collect();
        let curve = RatingCurve::new(&many).unwrap();
        assert_eq!(curve.points.len(), 234);
        assert_eq!(curve.points.last(), Some(&(1.0, 0.0)));
    }
}
