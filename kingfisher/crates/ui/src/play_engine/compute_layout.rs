//! Board sizing, the stack breakpoint and the bounds probe of the play view.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Bounds, Context, IntoElement, Pixels, WeakEntity, Window, canvas, prelude::*};

use super::PlayEngineView;
use crate::apply_theme::Theme;

/// Below this width the panel moves below the board.
pub(super) const STACK_BREAKPOINT: f32 = 900.0;
const PANEL_MIN_WIDTH: f32 = 320.0;
pub(super) const PLAYER_ROW_HEIGHT: f32 = 52.0;

/// The measured outer size of the play view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoardLayout {
    /// Available width.
    pub width: f32,
    /// Available height.
    pub height: f32,
    /// Whether the panel sits below the board.
    pub stacked: bool,
}

/// Picks the largest square board that fits the layout.
pub(super) fn board_side_for(layout: &BoardLayout, theme: &Theme) -> f32 {
    if layout.stacked {
        let outer = theme.spacing.md * 2.0;
        let by_width = (layout.width - outer).max(160.0);
        let by_height = (layout.height * 0.27).max(160.0);
        by_width.min(by_height)
    } else {
        let outer = theme.spacing.lg * 2.0;
        let by_width = (layout.width - PANEL_MIN_WIDTH - outer - theme.spacing.lg).max(200.0);
        let overhead = outer + PLAYER_ROW_HEIGHT * 2.0 + theme.spacing.xs * 4.0;
        let by_height = (layout.height - overhead).max(200.0);
        by_width.min(by_height)
    }
}

impl PlayEngineView {
    pub(super) fn stage_layout(
        &mut self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> BoardLayout {
        let theme = Theme::current(cx);
        let layout = BoardLayout {
            width,
            height,
            stacked: width < STACK_BREAKPOINT,
        };
        let side = board_side_for(&layout, &theme);
        if (self.board_side - side).abs() > 0.5 {
            self.board_side = side;
            self.sync_board(cx);
        }
        layout
    }

    pub(super) fn viewport_layout(&self, window: &Window) -> BoardLayout {
        let own = *self.bounds.borrow();
        let viewport = window.viewport_size();
        let width = own.map_or(f32::from(viewport.width), |bounds| {
            f32::from(bounds.size.width)
        });
        let height = own.map_or(f32::from(viewport.height), |bounds| {
            f32::from(bounds.size.height)
        });
        BoardLayout {
            width,
            height,
            stacked: width < STACK_BREAKPOINT,
        }
    }

    pub(super) fn bounds_probe(&self, weak: WeakEntity<Self>) -> impl IntoElement {
        let slot = Rc::clone(&self.bounds);
        canvas(
            move |bounds, window, cx| {
                if update_bounds(&slot, bounds) {
                    schedule_layout_refresh(weak, window, cx);
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(super) fn refresh_layout(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }
}

fn update_bounds(slot: &Rc<RefCell<Option<Bounds<Pixels>>>>, bounds: Bounds<Pixels>) -> bool {
    let mut guard = slot.borrow_mut();
    let current = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let previous = guard.map(|old| (f32::from(old.size.width), f32::from(old.size.height)));
    *guard = Some(bounds);
    previous != Some(current)
}

fn schedule_layout_refresh(weak: WeakEntity<PlayEngineView>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |_window, cx| {
        drop(weak.update(cx, |view, cx| view.refresh_layout(cx)));
    });
}
