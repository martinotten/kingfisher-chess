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

const MATE_CENTIPAWNS: i32 = 1_000;

impl Score {
    /// White's win chance for this evaluation.
    ///
    /// Mate zero does not say who is mated and counts as balanced until it is
    /// resolved with [`Score::resolve_mate_zero`].
    pub fn white_win_chance(self) -> WinChance {
        let centipawns = match self {
            Self::Centipawns(value) => value.clamp(-MATE_CENTIPAWNS, MATE_CENTIPAWNS),
            Self::Mate(moves) => moves.signum() * MATE_CENTIPAWNS,
        };
        WinChance::from_centipawns(f64::from(centipawns))
    }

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

/// Win probability in the closed interval `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct WinChance(f64);

impl WinChance {
    /// The one formula that turns an advantage into a win chance.
    pub(crate) fn from_centipawns(centipawns: f64) -> Self {
        let raw = 50.0 + 50.0 * (2.0 / (1.0 + (-0.003_682_08 * centipawns).exp()) - 1.0);
        Self(raw.clamp(0.0, 100.0))
    }

    /// Clamps a finite percentage into `0..=100`.
    pub fn from_percent(value: f64) -> Option<Self> {
        value.is_finite().then(|| Self(value.clamp(0.0, 100.0)))
    }

    /// Numeric percentage.
    pub fn value(self) -> f64 {
        self.0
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

    #[test]
    fn white_win_chance_takes_centipawns_and_mates() {
        assert_eq!(Score::Centipawns(0).white_win_chance().value(), 50.0);
        assert!((Score::Centipawns(100).white_win_chance().value() - 59.101).abs() < 0.001);
        assert_eq!(
            Score::Centipawns(9_000).white_win_chance(),
            Score::Mate(3).white_win_chance()
        );
        assert!((Score::Mate(-3).white_win_chance().value() - 2.455).abs() < 0.001);
        assert_eq!(Score::Mate(0).white_win_chance().value(), 50.0);
    }
}
