//! Whether a move gave up material as a sacrifice.

use shakmaty::{Chess, Color, Position, Square};

use crate::count_material::count_material;

/// A sacrifice gives up at least this many pawn points after sensible captures.
const SACRIFICE_POINTS: i32 = 2;

/// Whether `mover`'s move from `before` to `after` sacrificed material.
///
/// The comparison uses the material before the move and the worst material
/// for the mover after the opponent's best capture exchange, including legal
/// recaptures. Equal trades and defended pieces are not sacrifices.
pub fn is_sacrifice(before: &Chess, after: &Chess, mover: Color) -> bool {
    let before_points = material_points(before, mover);
    let after_points = worst_after_captures(after, mover);
    before_points.saturating_sub(after_points) >= SACRIFICE_POINTS
}

fn material_points(position: &Chess, mover: Color) -> i32 {
    let advantage = count_material(position).advantage.0;
    match mover {
        Color::White => advantage,
        Color::Black => -advantage,
    }
}

fn worst_after_captures(position: &Chess, mover: Color) -> i32 {
    let base = material_points(position, mover);
    if position.turn() == mover {
        return base;
    }
    let mut worst = base;
    for mv in position.legal_moves() {
        if !mv.is_capture() {
            continue;
        }
        if let Ok(next) = position.clone().play(mv) {
            let value = exchange_on_square(&next, mover, mv.to());
            if value < worst {
                worst = value;
            }
        }
    }
    worst
}

fn exchange_on_square(position: &Chess, mover: Color, square: Square) -> i32 {
    let base = material_points(position, mover);
    let side = position.turn();
    let mut best = base;
    for mv in position.legal_moves() {
        if !mv.is_capture() || mv.to() != square {
            continue;
        }
        if let Ok(next) = position.clone().play(mv) {
            let value = exchange_on_square(&next, mover, square);
            if (side == mover && value > best) || (side != mover && value < best) {
                best = value;
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use shakmaty::fen::Fen;
    use shakmaty::{CastlingMode, Chess, Color};

    use super::is_sacrifice;

    fn position(fen: &str) -> Chess {
        fen.parse::<Fen>()
            .expect("test FEN")
            .into_position::<Chess>(CastlingMode::Standard)
            .expect("legal test position")
    }

    #[test]
    fn sacrifice_table_matches_material_before_and_best_exchange() {
        let cases = [
            (
                "real sacrifice",
                "4k3/8/3q4/8/4K3/8/8/8 b - - 0 1",
                "4k3/8/8/3q4/4K3/8/8/8 w - - 0 1",
                Color::Black,
                true,
            ),
            (
                "equal trade",
                "3qk3/8/8/8/8/8/8/3QK3 b - - 0 1",
                "4k3/8/8/8/8/8/8/3qK3 w - - 0 1",
                Color::Black,
                false,
            ),
            (
                "defended piece attacked by the queen",
                "4k3/6q1/8/8/8/8/1P6/1N2K3 w - - 0 1",
                "4k3/6q1/8/8/8/2N5/1P6/4K3 b - - 0 1",
                Color::White,
                false,
            ),
            (
                "piece already lost before",
                "4k3/3q4/8/8/8/8/7P/4K3 w - - 0 1",
                "4k3/3q4/8/8/8/8/7P/7K b - - 0 1",
                Color::White,
                false,
            ),
            (
                "pinned defender",
                "4r2k/5b2/8/8/8/8/1N2B3/4K3 w - - 0 1",
                "4r2k/5b2/8/8/2N5/8/4B3/4K3 b - - 0 1",
                Color::White,
                true,
            ),
        ];
        for (name, before, after, mover, expected) in cases {
            let before = position(before);
            let after = position(after);
            assert_eq!(is_sacrifice(&before, &after, mover), expected, "{name}");
        }
    }
}
