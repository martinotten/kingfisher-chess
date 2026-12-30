//! Move quality grading and annotation glyph lookup.

use shakmaty::Color;

use super::calculate_scores::{Centipawns, Eval, calculate_win_chance, normalize_score};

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

    /// PGN annotation glyph.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Brilliant => "!!",
            Self::Good => "!",
            Self::Interesting => "!?",
            Self::Dubious => "?!",
            Self::Mistake => "?",
            Self::Blunder => "??",
        }
    }

    /// Canonical numeric annotation glyph.
    pub fn nag(self) -> u8 {
        match self {
            Self::Brilliant => 3,
            Self::Good => 1,
            Self::Interesting => 5,
            Self::Dubious => 6,
            Self::Mistake => 2,
            Self::Blunder => 4,
        }
    }

    /// English quality name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Brilliant => "Brilliant",
            Self::Good => "Good",
            Self::Interesting => "Interesting",
            Self::Dubious => "Dubious",
            Self::Mistake => "Mistake",
            Self::Blunder => "Blunder",
        }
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
    pub fn from_glyph(glyph: &str) -> Option<Self> {
        match glyph {
            "!!" => Some(Self::Brilliant),
            "!" => Some(Self::Good),
            "!?" => Some(Self::Interesting),
            "?!" => Some(Self::Dubious),
            "?" => Some(Self::Mistake),
            "??" => Some(Self::Blunder),
            _ => None,
        }
    }
}

/// One annotation glyph and its canonical NAG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Annotation {
    /// Display glyph.
    pub glyph: &'static str,
    /// Canonical numeric annotation glyph.
    pub nag: u8,
    /// Move quality when the annotation is one of the basic six.
    pub quality: Option<MoveQuality>,
}

const ANNOTATION_TABLE: [(&str, u8); 26] = [
    ("", 0),
    ("!!", 3),
    ("!", 1),
    ("!?", 5),
    ("?!", 6),
    ("?", 2),
    ("??", 4),
    ("+-", 18),
    ("±", 16),
    ("⩲", 14),
    ("=", 10),
    ("∞", 13),
    ("⩱", 15),
    ("∓", 17),
    ("-+", 19),
    ("N", 146),
    ("↑↑", 32),
    ("↑", 36),
    ("→", 40),
    ("⇆", 132),
    ("=∞", 44),
    ("⊕", 138),
    ("∆", 140),
    ("□", 7),
    ("⨀", 22),
    ("⊗", 9),
];

fn glyph_for_nag(nag: u8) -> Option<&'static str> {
    Some(match nag {
        1 => "!",
        2 => "?",
        3 => "!!",
        4 => "??",
        5 => "!?",
        6 => "?!",
        7 => "□",
        9 => "⊗",
        10 => "=",
        13 => "∞",
        14 => "⩲",
        15 => "⩱",
        16 => "±",
        17 => "∓",
        18 => "+-",
        19 => "-+",
        22 | 23 => "⨀",
        32 | 33 => "↑↑",
        36 | 37 => "↑",
        40 | 41 => "→",
        44 | 45 => "=∞",
        132 | 133 => "⇆",
        138 | 139 => "⊕",
        140 => "∆",
        146 => "N",
        _ => return None,
    })
}

/// Looks an annotation up by glyph.
pub fn annotation_for_glyph(glyph: &str) -> Option<Annotation> {
    let (glyph, nag) = ANNOTATION_TABLE
        .iter()
        .find(|(candidate, _)| *candidate == glyph)?;
    Some(Annotation {
        glyph,
        nag: *nag,
        quality: MoveQuality::from_glyph(glyph),
    })
}

/// Looks an annotation up by numeric annotation glyph.
pub fn annotation_for_nag(nag: u8) -> Option<Annotation> {
    annotation_for_glyph(glyph_for_nag(nag)?)
}

/// Maps NAGs to annotations sorted by canonical NAG; unknown NAGs are ignored.
pub fn annotations_from_nags(nags: &[u8]) -> Vec<Annotation> {
    let mut annotations: Vec<Annotation> = nags
        .iter()
        .filter_map(|&nag| annotation_for_nag(nag))
        .collect();
    annotations.sort_by_key(|annotation| annotation.nag);
    annotations
}

/// A candidate move with its evaluation and optional SAN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankedMove<'a> {
    /// Score from White's point of view.
    pub score: Eval,
    /// SAN of the candidate's first move.
    pub san: Option<&'a str>,
}

/// Inputs that decide a move's quality.
#[derive(Clone, Copy, Debug)]
pub struct MoveContext<'a> {
    /// Evaluation before the previous move.
    pub two_moves_ago: Option<Eval>,
    /// Evaluation before the current move.
    pub previous: Option<Eval>,
    /// Evaluation after the current move.
    pub current: Eval,
    /// Side that played the current move.
    pub mover: Color,
    /// Candidate moves evaluated before the current move, best first.
    pub previous_best: &'a [RankedMove<'a>],
    /// Whether the current move gave material away.
    pub sacrifice: bool,
    /// SAN of the played move.
    pub played_san: Option<&'a str>,
}

fn win_chance(centipawns: f64) -> f64 {
    calculate_win_chance(Centipawns(centipawns)).value()
}

/// Grades a move from the evaluations around it.
///
/// A swing of more than 20, 10 or 5 win-chance points makes the move a
/// blunder, mistake or dubious move. A sacrifice that is the best move is
/// brilliant or good when it swings the game; another sacrifice that still
/// leaves the mover better than -200 centipawns is interesting.
pub fn judge_move(context: &MoveContext<'_>) -> Option<MoveQuality> {
    let mover = context.mover;
    let previous = context
        .previous
        .unwrap_or(Eval::Centipawns(Centipawns(0.0)));
    let prev_cp = normalize_score(previous, mover).0;
    let next_cp = normalize_score(context.current, mover).0;
    let diff = win_chance(prev_cp) - win_chance(next_cp);
    if diff > 20.0 {
        return Some(MoveQuality::Blunder);
    }
    if diff > 10.0 {
        return Some(MoveQuality::Mistake);
    }
    if diff > 5.0 {
        return Some(MoveQuality::Dubious);
    }
    praise(context, next_cp)
}

fn praise(context: &MoveContext<'_>, next_cp: f64) -> Option<MoveQuality> {
    let (best, fallback) = candidate_pair(context.previous_best)?;
    let mover = context.mover;
    let best_cp = normalize_score(best.score, mover).0;
    let fallback_cp = normalize_score(fallback.score, mover).0;
    let best_gap = win_chance(best_cp) - win_chance(fallback_cp);
    let is_best = best_gap > 10.0 && best.san == context.played_san;
    if !is_best {
        return (context.sacrifice && next_cp > -200.0).then_some(MoveQuality::Interesting);
    }
    if context.sacrifice {
        return Some(MoveQuality::Brilliant);
    }
    let earlier = context
        .two_moves_ago
        .unwrap_or(Eval::Centipawns(Centipawns(0.0)));
    let earlier_cp = normalize_score(earlier, mover).0;
    (win_chance(best_cp) - win_chance(earlier_cp) > 5.0).then_some(MoveQuality::Good)
}

fn candidate_pair<'a>(
    candidates: &'a [RankedMove<'a>],
) -> Option<(&'a RankedMove<'a>, &'a RankedMove<'a>)> {
    Some((candidates.first()?, candidates.get(1)?))
}
