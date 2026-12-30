//! Board arrows drawn from the analysis flow's evaluation arrows.

use kingfisher_app::analyse_position::EvalArrow;

use crate::draw_board::{Arrow, ShapeColor};

fn arrow_color(arrow: &EvalArrow) -> ShapeColor {
    if arrow.best {
        return ShapeColor::Engine;
    }
    match arrow.slot % 4 {
        0 => ShapeColor::Green,
        1 => ShapeColor::Blue,
        2 => ShapeColor::Yellow,
        _ => ShapeColor::Red,
    }
}

/// The width in board squares; weaker lines are thinner.
pub fn arrow_width(arrow: &EvalArrow) -> f32 {
    let loss = if arrow.win_chance_loss.is_finite() {
        arrow.win_chance_loss.max(0.0) as f32
    } else {
        0.0
    };
    let base = if arrow.best { 0.22 } else { 0.16 };
    (base - loss * 0.008).clamp(0.07, 0.22)
}

fn arrow_opacity(arrow: &EvalArrow) -> f32 {
    if arrow.best { 0.9 } else { 0.55 }
}

/// Converts the app's evaluation arrows into drawable board arrows.
pub fn build_board_arrows(arrows: &[EvalArrow]) -> Vec<Arrow> {
    arrows
        .iter()
        .map(|arrow| {
            Arrow::new(arrow.from, arrow.to, arrow_color(arrow))
                .width(arrow_width(arrow))
                .opacity(arrow_opacity(arrow))
        })
        .collect()
}
