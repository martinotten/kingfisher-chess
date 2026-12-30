//! Move quality grading and annotation glyph lookup.

use crate::game_tree::Glyph;
use crate::position_score::Score;

use shakmaty::Color;

use super::calculate_scores::{Centipawns, calculate_win_chance, normalize_score};

/// Quality assigned to a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveQuality {
    /// Brilliant sacrifice.
    Brilliant,
    /// Good move.
    Good,
    /// Interesting sacrifice.
    Interesting,
    /// Dubious move.
    Dubious,
    /// Mistake.
    Mistake,
    /// Blunder.
    Blunder,
}

impl MoveQuality {
    /// The six basic qualities in display order.
    pub const BASIC: [MoveQuality; 6] = [
        MoveQuality::Brilliant,
        MoveQuality::Good,
        MoveQuality::Interesting,
        MoveQuality::Dubious,
        MoveQuality::Mistake,
        MoveQuality::Blunder,
    ];

    /// Annotation glyph of this quality.
    pub fn glyph(self) -> Glyph {
        Glyph(match self {
            Self::Brilliant => 3,
            Self::Good => 1,
            Self::Interesting => 5,
            Self::Dubious => 6,
            Self::Mistake => 2,
            Self::Blunder => 4,
        })
    }

    /// Position in [`MoveQuality::BASIC`].
    pub fn index(self) -> usize {
        match self {
            Self::Brilliant => 0,
            Self::Good => 1,
            Self::Interesting => 2,
            Self::Dubious => 3,
            Self::Mistake => 4,
            Self::Blunder => 5,
        }
    }

    /// Parses a basic annotation glyph.
    pub fn from_glyph(glyph: Glyph) -> Option<Self> {
        Self::BASIC
            .iter()
            .copied()
            .find(|quality| quality.glyph() == glyph)
    }
}

/// One annotation glyph with its move quality when it is basic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Annotation {
    /// Canonical annotation glyph.
    pub glyph: Glyph,
    /// Move quality for the six basic annotations.
    pub quality: Option<MoveQuality>,
}

/// Looks an annotation up by glyph, normalising symbol aliases.
pub fn annotation_for_glyph(glyph: Glyph) -> Option<Annotation> {
    let canonical = Glyph::from_symbol(glyph.symbol()?)?;
    Some(Annotation {
        glyph: canonical,
        quality: MoveQuality::from_glyph(canonical),
    })
}

/// Maps glyphs to annotations sorted by canonical glyph; unknown ones are
/// ignored.
pub fn annotations_from_glyphs(glyphs: &[Glyph]) -> Vec<Annotation> {
    let mut annotations: Vec<Annotation> = glyphs
        .iter()
        .filter_map(|&glyph| annotation_for_glyph(glyph))
        .collect();
    annotations.sort_by_key(|annotation| annotation.glyph.0);
    annotations
}

/// A candidate move with its evaluation and optional SAN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankedMove<'a> {
    /// Score from White's point of view.
    pub score: Score,
    /// SAN of the candidate's first move.
    pub san: Option<&'a str>,
}

/// Inputs that decide a move's quality.
#[derive(Clone, Copy, Debug)]
pub struct MoveContext<'a> {
    /// Evaluation before the previous move.
    pub two_moves_ago: Option<Score>,
    /// Evaluation before the current move.
    pub previous: Option<Score>,
    /// Evaluation after the current move.
    pub current: Score,
    /// Side that played the current move.
    pub mover: Color,
    /// Candidate moves evaluated before the current move, best first.
    pub previous_best: &'a [RankedMove<'a>],
    /// Whether the current move gave material away.
    pub sacrifice: bool,
    /// SAN of the played move.
    pub played_san: Option<&'a str>,
}

fn win_chance(centipawns: Centipawns) -> f64 {
    calculate_win_chance(centipawns).value()
}

fn exceeds(value: f64, limit: f64) -> bool {
    value > limit
}

/// Grades a move from the evaluations around it.
pub fn judge_move(context: &MoveContext<'_>) -> Option<MoveQuality> {
    judge_move_with(context, || context.sacrifice)
}

/// Grades a move, asking for the sacrifice only when the grade depends on it.
pub fn judge_move_with(
    context: &MoveContext<'_>,
    sacrifice: impl FnOnce() -> bool,
) -> Option<MoveQuality> {
    let mover = context.mover;
    let previous = context.previous.unwrap_or(Score::Centipawns(0));
    let prev_cp = normalize_score(previous, mover)?;
    let next_cp = normalize_score(context.current, mover)?;
    let diff = win_chance(prev_cp) - win_chance(next_cp);
    if exceeds(diff, 20.0) {
        return Some(MoveQuality::Blunder);
    }
    if exceeds(diff, 10.0) {
        return Some(MoveQuality::Mistake);
    }
    if exceeds(diff, 5.0) {
        return Some(MoveQuality::Dubious);
    }
    praise(context, next_cp, sacrifice)
}

fn praise(
    context: &MoveContext<'_>,
    next_cp: Centipawns,
    sacrifice: impl FnOnce() -> bool,
) -> Option<MoveQuality> {
    let (best, fallback) = candidate_pair(context.previous_best)?;
    let mover = context.mover;
    let best_cp = normalize_score(best.score, mover)?;
    let fallback_cp = normalize_score(fallback.score, mover)?;
    let best_gap = win_chance(best_cp) - win_chance(fallback_cp);
    let is_best = exceeds(best_gap, 10.0) && best.san == context.played_san;
    if !is_best {
        return (exceeds(next_cp.value(), -200.0) && sacrifice())
            .then_some(MoveQuality::Interesting);
    }
    if sacrifice() {
        return Some(MoveQuality::Brilliant);
    }
    let earlier = context.two_moves_ago.unwrap_or(Score::Centipawns(0));
    let earlier_cp = normalize_score(earlier, mover)?;
    exceeds(win_chance(best_cp) - win_chance(earlier_cp), 5.0).then_some(MoveQuality::Good)
}

fn candidate_pair<'a>(
    candidates: &'a [RankedMove<'a>],
) -> Option<(&'a RankedMove<'a>, &'a RankedMove<'a>)> {
    Some((candidates.first()?, candidates.get(1)?))
}

#[cfg(test)]
mod tests {
    use super::exceeds;

    #[test]
    fn exceeding_a_threshold_is_strict() {
        assert!(!exceeds(20.0, 20.0));
        assert!(exceeds(20.001, 20.0));
        assert!(!exceeds(5.0, 5.0));
        assert!(!exceeds(-200.0, -200.0));
        assert!(exceeds(-199.0, -200.0));
    }
}
