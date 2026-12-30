//! Whether a move gave up material as a sacrifice.

use shakmaty::{Chess, Color, Move, Position, Role, Square};

use crate::count_material::count_material;

/// A sacrifice gives up at least this many pawn points after sensible captures.
const SACRIFICE_POINTS: i32 = 2;

/// Whether `mover`'s move from `before` to `after` sacrificed material.
///
/// A sacrifice loses at least two pawn points after the opponent's best
/// capture exchange, and some alternative legal move from `before` would have
/// lost less. A piece that was lost anyway, such as in a fork, is not a
/// sacrifice.
pub fn is_sacrifice(before: &Chess, after: &Chess, mover: Color) -> bool {
    let before_points = material_points(before, mover);
    let after_points = worst_after_captures(after, mover);
    if before_points.saturating_sub(after_points) < SACRIFICE_POINTS {
        return false;
    }
    has_saving_alternative(before, mover, before_points)
}

fn material_points(position: &Chess, mover: Color) -> i32 {
    let advantage = count_material(position).advantage.0;
    match mover {
        Color::White => advantage,
        Color::Black => -advantage,
    }
}

fn has_saving_alternative(before: &Chess, mover: Color, before_points: i32) -> bool {
    before.legal_moves().into_iter().any(|mv| {
        let Ok(after) = before.clone().play(mv) else {
            return false;
        };
        let lost = before_points.saturating_sub(worst_after_captures(&after, mover));
        lost < SACRIFICE_POINTS
    })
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

/// Points for `mover` when both sides capture on `square` as long as it pays:
/// nobody has to continue an exchange that loses material.
fn exchange_on_square(position: &Chess, mover: Color, square: Square) -> i32 {
    let stop = material_points(position, mover);
    let continued = cheapest_capture(position, square)
        .and_then(|capture| position.clone().play(capture).ok())
        .map(|next| exchange_on_square(&next, mover, square));
    match continued {
        Some(value) if position.turn() == mover => stop.max(value),
        Some(value) => stop.min(value),
        None => stop,
    }
}

fn cheapest_capture(position: &Chess, square: Square) -> Option<Move> {
    position
        .legal_moves()
        .into_iter()
        .filter(|mv| mv.is_capture() && mv.to() == square)
        .min_by_key(|mv| piece_value(mv.role()))
}

fn piece_value(role: Role) -> i32 {
    match role {
        Role::Pawn => 1,
        Role::Knight | Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 100,
    }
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
    fn nobody_has_to_continue_a_losing_exchange() {
        let cases = [
            (
                "trade where the queen could recapture on a defended square",
                "4k3/8/4pn2/3n4/8/2N5/8/3QK3 w - - 0 1",
                "4k3/8/4pn2/3N4/8/8/8/3QK3 b - - 0 1",
                Color::White,
                false,
            ),
            (
                "opponent stops before losing the queen",
                "3qk3/8/4p3/8/4P3/2N5/8/3R2K1 w - - 0 1",
                "3qk3/8/4p3/3N4/4P3/8/8/3R2K1 b - - 0 1",
                Color::White,
                true,
            ),
        ];
        for (name, before, after, mover, expected) in cases {
            let sacrificed = is_sacrifice(&position(before), &position(after), mover);
            assert_eq!(sacrificed, expected, "{name}");
        }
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
                "forked rook is lost anyway",
                "7k/8/8/8/8/5n2/8/4R1K1 w - - 0 1",
                "7k/8/8/8/8/5n2/8/4R2K b - - 0 1",
                Color::White,
                false,
            ),
            (
                "trapped bishop is lost anyway",
                "7k/8/8/8/8/1n6/1P5K/B7 w - - 0 1",
                "7k/8/8/8/8/1n5K/1P6/B7 b - - 0 1",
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

    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "the test measures exchange search time on a crowded square"
    )]
    fn crowded_square_exchange_finishes_with_least_valuable_attackers_first() {
        let position = position("3r2k1/B7/2n1n3/1Np1pN2/3Q4/2P1P3/8/7K b - - 0 1");
        let started = std::time::Instant::now();
        let value = super::exchange_on_square(&position, Color::White, shakmaty::Square::D4);
        let elapsed = started.elapsed();
        assert!(elapsed.as_millis() < 200, "exchange took {elapsed:?}");
        assert!(value < super::material_points(&position, Color::White));
    }
}
