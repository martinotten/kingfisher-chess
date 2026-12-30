//! White-oriented evaluation scores and win/draw/loss expectations.

use shakmaty::Color;

/// An evaluation from White's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Score {
    /// Centipawns from White's point of view.
    Centipawns(i32),
    /// Mate in this many moves from White's point of view; negative when
    /// White is mated. Zero does not say who is mated; resolve it explicitly
    /// with [`Score::resolve_mate_zero`] using the mated side.
    Mate(i32),
}

impl Score {
    /// Resolves [`Score::Mate(0)`] using the side that is checkmated.
    ///
    /// Any other score, including a non-zero mate, is returned unchanged.
    pub const fn resolve_mate_zero(self, mated: Color) -> Self {
        match self {
            Self::Mate(0) => Self::Mate(match mated {
                Color::White => -1,
                Color::Black => 1,
            }),
            other => other,
        }
    }
}

/// White win, draw and loss expectation in integer units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wdl {
    /// White win expectation.
    pub win: u16,
    /// Draw expectation.
    pub draw: u16,
    /// Loss expectation.
    pub loss: u16,
}

#[cfg(test)]
mod tests {
    use super::Score;
    use shakmaty::Color;

    #[test]
    fn mate_zero_resolves_for_explicitly_mated_side() {
        assert_eq!(
            Score::Mate(0).resolve_mate_zero(Color::White),
            Score::Mate(-1)
        );
        assert_eq!(
            Score::Mate(0).resolve_mate_zero(Color::Black),
            Score::Mate(1)
        );
        assert_eq!(
            Score::Mate(3).resolve_mate_zero(Color::White),
            Score::Mate(3)
        );
        assert_eq!(
            Score::Mate(-2).resolve_mate_zero(Color::Black),
            Score::Mate(-2)
        );
        assert_eq!(
            Score::Centipawns(0).resolve_mate_zero(Color::White),
            Score::Centipawns(0)
        );
    }
}
