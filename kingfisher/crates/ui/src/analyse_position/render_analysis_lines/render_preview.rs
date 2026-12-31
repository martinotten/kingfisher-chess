//! The small board that shows where a move of an engine line leads.

use gpui::{Context, Entity, IntoElement, Render, Role, Window, div, prelude::*, px};
use shakmaty::{Chess, Move, Position};

use crate::apply_theme::Theme;
use crate::draw_board::{Board, Orientation};

const PREVIEW_SIDE: f32 = 224.0;

/// The position after some moves of an engine line.
pub(super) struct LinePreview {
    board: Entity<Board>,
}

impl LinePreview {
    /// Shows `start` after `moves`, as far as they are legal.
    pub(super) fn new(
        start: &Chess,
        moves: &[Move],
        orientation: Orientation,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut position = start.clone();
        let mut last = None;
        for played in moves {
            let Ok(next) = position.clone().play(*played) else {
                break;
            };
            position = next;
            last = played.from().map(|from| (from, played.to()));
        }
        let mut board = Board::from_position("analysis-preview-board", &position)
            .side(PREVIEW_SIDE)
            .orientation(orientation);
        if let Some((from, to)) = last {
            board = board.last_move(from, to);
        }
        Self {
            board: cx.new(|_| board),
        }
    }
}

impl Render for LinePreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        div()
            .id("analysis-preview")
            .debug_selector(|| "analysis-preview".to_owned())
            .role(Role::Tooltip)
            .p(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(self.board.clone())
    }
}
