//! Turns a drawn arrow to a line a piece could move along.

use shakmaty::{Square, attacks};

/// The square nearest to `to` that a queen or a knight on `from` could reach.
///
/// Of two squares equally near the one farther from `from` wins, so the arrow keeps its length.
pub(super) fn snap_arrow(from: Square, to: Square) -> Square {
    let reached =
        attacks::queen_attacks(from, shakmaty::Bitboard::EMPTY) | attacks::knight_attacks(from);
    let nearest = reached
        .into_iter()
        .min_by_key(|square| (gap(*square, to), std::cmp::Reverse(gap(*square, from))));
    nearest.unwrap_or(to)
}

/// The squared distance between the centres of two squares.
fn gap(one: Square, other: Square) -> u32 {
    let files = u32::from(one.file()).abs_diff(u32::from(other.file()));
    let ranks = u32::from(one.rank()).abs_diff(u32::from(other.rank()));
    files * files + ranks * ranks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrow_turns_to_the_nearest_line_and_keeps_its_length() {
        for (from, drawn, snapped) in [
            (Square::E2, Square::E4, Square::E4),
            (Square::G1, Square::F3, Square::F3),
            (Square::A1, Square::H8, Square::H8),
            (Square::A1, Square::D2, Square::D1),
            (Square::A1, Square::C4, Square::D4),
            (Square::A1, Square::B8, Square::A8),
            (Square::H8, Square::G4, Square::H4),
            (Square::H8, Square::A7, Square::A8),
            (Square::F1, Square::H4, Square::H3),
        ] {
            assert_eq!(snap_arrow(from, drawn), snapped, "{from}{drawn}");
        }
    }
}
