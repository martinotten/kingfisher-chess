//! Pieces sliding from where they stood to where they stand now.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, ElementId, IntoElement, Styled, ease_out_quint, px,
};
use serde::{Deserialize, Serialize};
use shakmaty::{Board, Square};

use super::compute_geometry::BoardGeometry;

/// More pieces than this never move at once in a game: another position is shown.
const MOST_SLIDES: usize = 4;

/// How fast pieces slide to their new square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideSpeed {
    /// Pieces jump.
    Off,
    /// Quick.
    Fast,
    /// Easy to follow.
    #[default]
    Normal,
    /// For showing moves to others.
    Slow,
}

impl SlideSpeed {
    /// The time a piece is under way, or `None` when it jumps.
    pub fn duration(self) -> Option<Duration> {
        let millis = match self {
            Self::Off => return None,
            Self::Fast => 90,
            Self::Normal => 180,
            Self::Slow => 400,
        };
        Some(Duration::from_millis(millis))
    }
}

/// One piece under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slide {
    /// Where the piece comes from.
    pub from: Square,
    /// Where it stands now.
    pub to: Square,
}

/// The pieces under way after one change of the position.
#[derive(Clone, Debug, PartialEq)]
pub struct Slides {
    pieces: Rc<[Slide]>,
    duration: Duration,
    /// Tells one change from the next, so that each starts from the beginning.
    change: usize,
}

impl Slides {
    /// Starts to slide `pieces`; `change` differs for each new position.
    pub fn new(pieces: Vec<Slide>, duration: Duration, change: usize) -> Self {
        Self {
            pieces: pieces.into(),
            duration,
            change,
        }
    }

    /// The pieces under way.
    pub fn pieces(&self) -> &[Slide] {
        &self.pieces
    }

    /// Lets the element of the piece on `to` slide there, if it is under way.
    pub(super) fn animate<E>(&self, element: E, to: Square, geometry: BoardGeometry) -> AnyElement
    where
        E: IntoElement + Styled + 'static,
    {
        let slide = self.pieces.iter().find(|slide| slide.to == to);
        let ends = slide.and_then(|slide| {
            let start = geometry.square_rect(slide.from)?;
            Some((start, geometry.square_rect(slide.to)?))
        });
        let Some((start, end)) = ends else {
            return element.into_any_element();
        };
        let id = ElementId::from(format!("slide-{}-{to}", self.change));
        let animation = Animation::new(self.duration).with_easing(ease_out_quint());
        let between = |start: f32, end: f32, done: f32| px(start + (end - start) * done);
        element
            .with_animation(id, animation, move |element, done| {
                element
                    .left(between(start.x, end.x, done))
                    .top(between(start.y, end.y, done))
            })
            .into_any_element()
    }
}

/// Which pieces moved between two placements. Empty when they do not belong together.
pub fn find_slides(before: &Board, after: &Board) -> Vec<Slide> {
    let mut left: Vec<Square> = changed(before, after);
    let mut slides = Vec::new();
    for to in changed(after, before) {
        let piece = after.piece_at(to);
        let candidates = left.iter().enumerate();
        let nearest = candidates
            .filter(|(_, from)| before.piece_at(**from) == piece)
            .min_by_key(|(_, from)| from.distance(to));
        if let Some((index, from)) = nearest {
            slides.push(Slide { from: *from, to });
            left.swap_remove(index);
        }
    }
    if slides.len() > MOST_SLIDES {
        slides.clear();
    }
    slides
}

/// The occupied squares of `board` that look different on `other`.
fn changed(board: &Board, other: &Board) -> Vec<Square> {
    let squares = board.occupied().into_iter();
    squares
        .filter(|square| board.piece_at(*square) != other.piece_at(*square))
        .collect()
}
