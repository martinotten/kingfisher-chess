//! How fast a game was played, read from its time control.

/// Moves a game is expected to last when its increment is counted.
const EXPECTED_MOVES: u32 = 40;

/// The class of a time control, with the limits Lichess uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Speed {
    /// Less than three minutes.
    Bullet,
    /// Less than eight minutes.
    Blitz,
    /// Less than 25 minutes.
    Rapid,
    /// Everything slower that is played in one sitting.
    Classical,
    /// Days for each move, or no limit.
    Correspondence,
}

impl Speed {
    /// Reads the PGN tag `TimeControl`, such as `180+2` or `40/7200:3600`.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let tag = tag.trim();
        if tag == "-" || tag.starts_with("1/") {
            return Some(Self::Correspondence);
        }
        let first = tag.split(':').next()?;
        let first = first.rsplit('/').next()?;
        let (base, increment) = first.split_once('+').unwrap_or((first, "0"));
        let base: u32 = base.trim().parse().ok()?;
        let increment: u32 = increment.trim().parse().ok()?;
        let seconds = base.saturating_add(increment.saturating_mul(EXPECTED_MOVES));
        Some(match seconds {
            0..180 => Self::Bullet,
            180..480 => Self::Blitz,
            480..1500 => Self::Rapid,
            _ => Self::Classical,
        })
    }
}
