//! Board sizing, layout modes and the bounds probe of the play view.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Bounds, Context, IntoElement, Pixels, WeakEntity, Window, canvas, prelude::*};

use super::PlayEngineView;
use crate::apply_theme::Theme;

/// Below this width the panel moves below the board when height allows.
pub(super) const STACK_BREAKPOINT: f32 = 900.0;
/// Narrow width where the panel always goes below the board.
const STACK_WIDTH: f32 = 600.0;
/// Below this height the panel sits right with a narrow move list.
pub(super) const SHORT_HEIGHT: f32 = 700.0;
const PANEL_MIN_WIDTH: f32 = 320.0;
pub(super) const NARROW_PANEL_WIDTH: f32 = 210.0;
pub(super) const PLAYER_ROW_HEIGHT: f32 = 52.0;
/// The board must keep at least this share of the smaller side of the view.
pub(super) const BOARD_MIN_SHARE: f32 = 0.55;

/// Assumed for the first frame, before the view knows its own size.
const FIRST_FRAME_SIZE: (f32, f32) = (1280.0, 800.0);

/// The measured outer size of the play view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoardLayout {
    /// Available width.
    pub width: f32,
    /// Available height.
    pub height: f32,
    /// Whether the panel sits below the board.
    pub stacked: bool,
    /// Whether the panel sits right with a narrow move list.
    pub narrow: bool,
}

impl BoardLayout {
    /// Chooses the layout mode for a view of this size.
    pub(super) fn for_size(width: f32, height: f32) -> Self {
        let short = height < SHORT_HEIGHT && width >= STACK_WIDTH;
        let stacked = width < STACK_BREAKPOINT && !short;
        Self {
            width,
            height,
            stacked,
            narrow: short,
        }
    }

    pub(super) fn padding(self, theme: &Theme) -> f32 {
        if self.stacked || self.narrow {
            theme.spacing.md
        } else {
            theme.spacing.lg
        }
    }

    pub(super) fn gap(self, theme: &Theme) -> f32 {
        if self.narrow {
            theme.spacing.sm
        } else {
            theme.spacing.lg
        }
    }

    fn panel_width(self) -> f32 {
        if self.narrow {
            NARROW_PANEL_WIDTH
        } else {
            PANEL_MIN_WIDTH
        }
    }
}

/// Picks the largest square board that fits the layout.
pub(super) fn board_side_for(layout: &BoardLayout, theme: &Theme) -> f32 {
    let padding = layout.padding(theme);
    let outer = padding * 2.0;
    let by_width = if layout.stacked {
        (layout.width - outer).max(160.0)
    } else {
        (layout.width - layout.panel_width() - layout.gap(theme) - outer).max(160.0)
    };
    let by_height = if layout.stacked {
        f32::INFINITY
    } else {
        let overhead = PLAYER_ROW_HEIGHT * 2.0 + theme.spacing.xs * 2.0;
        (layout.height - outer - overhead).max(160.0)
    };
    by_width.min(by_height).max(board_floor(layout, theme))
}

fn board_floor(layout: &BoardLayout, theme: &Theme) -> f32 {
    let smaller = layout.width.min(layout.height);
    (smaller * BOARD_MIN_SHARE).max(160.0_f32.max(theme.spacing.md * 2.0))
}

impl PlayEngineView {
    pub(super) fn stage_layout(
        &mut self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> BoardLayout {
        let theme = Theme::current(cx);
        let layout = BoardLayout::for_size(width, height);
        let side = board_side_for(&layout, &theme);
        if (self.board_side - side).abs() > 0.5 {
            self.board_side = side;
            self.sync_board(cx);
        }
        layout
    }

    /// The layout for the area the view was given, once it has been measured.
    pub(super) fn own_layout(&self) -> BoardLayout {
        let (width, height) = self.bounds.borrow().map_or(FIRST_FRAME_SIZE, |bounds| {
            (f32::from(bounds.size.width), f32::from(bounds.size.height))
        });
        BoardLayout::for_size(width, height)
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
