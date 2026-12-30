//! White win chance from a White-perspective score; kept in one replaceable file.

use crate::run_engine::Score;

pub(super) fn white_win_chance(score: Score) -> f64 {
    let centipawns = match score {
        Score::Centipawns(cp) => f64::from(cp.clamp(-1000, 1000)),
        Score::Mate(mate) => {
            if mate > 0 {
                1000.0
            } else {
                -1000.0
            }
        }
    };
    50.0 + 50.0 * (2.0 / (1.0 + (-0.00368208 * centipawns).exp()) - 1.0)
}
