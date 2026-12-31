//! Board sizing, layout modes and bounds tracking of the setup view.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Bounds, Context, IntoElement, Pixels, WeakEntity, Window, canvas, prelude::*};

use super::SetupPositionView;

const STACK_BREAKPOINT: f32 = 900.0;
const BOARD_MIN: f32 = 220.0;
const BOARD_MAX: f32 = 560.0;
const STACKED_BOARD_MAX: f32 = 440.0;
const CONTROLS_MIN: f32 = 320.0;
const CONTROLS_MAX: f32 = 440.0;
const PADDING: f32 = 12.0;
const GAP: f32 = 12.0;
const HEADER_HEIGHT: f32 = 44.0;
const FIRST_FRAME: (f32, f32) = (1280.0, 760.0);

/// Chosen arrangement for the view's own size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SetupLayout {
    /// Available width.
    pub(super) width: f32,
    /// Available height.
    pub(super) height: f32,
    /// Whether the controls sit below the board.
    pub(super) stacked: bool,
    /// Outer padding.
    pub(super) padding: f32,
    /// Gap between board and controls.
    pub(super) gap: f32,
    /// Width of the controls column in wide layout.
    pub(super) controls_width: f32,
    /// Square board side in pixels.
    pub(super) board_side: f32,
}

impl SetupLayout {
    /// Computes the layout for the view's measured size.
    pub(super) fn for_size(width: f32, height: f32) -> Self {
        let stacked = width < STACK_BREAKPOINT;
        let controls_width = if stacked {
            (width - 2.0 * PADDING).max(0.0)
        } else {
            (width * 0.38).clamp(CONTROLS_MIN, CONTROLS_MAX)
        };
        let board_side = if stacked {
            let by_width = width - 2.0 * PADDING;
            let by_height = height * 0.55;
            by_width.min(by_height).clamp(180.0, STACKED_BOARD_MAX)
        } else {
            let by_width = width - 2.0 * PADDING - GAP - controls_width;
            let by_height = height - 2.0 * PADDING - HEADER_HEIGHT;
            by_width.min(by_height).clamp(BOARD_MIN, BOARD_MAX)
        };
        Self {
            width,
            height,
            stacked,
            padding: PADDING,
            gap: GAP,
            controls_width,
            board_side,
        }
    }
}

impl SetupPositionView {
    pub(super) fn own_layout(&self) -> SetupLayout {
        let (width, height) = self.bounds.borrow().map_or(FIRST_FRAME, |bounds| {
            (f32::from(bounds.size.width), f32::from(bounds.size.height))
        });
        SetupLayout::for_size(width, height)
    }

    pub(super) fn bounds_probe(&self, weak: WeakEntity<Self>) -> impl IntoElement {
        let slot = Rc::clone(&self.bounds);
        canvas(
            move |bounds, window, cx| {
                if update_bounds(&slot, bounds) {
                    schedule_refresh(weak, window, cx);
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

fn update_bounds(slot: &Rc<RefCell<Option<Bounds<Pixels>>>>, bounds: Bounds<Pixels>) -> bool {
    let mut guard = slot.borrow_mut();
    let current = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let previous = guard.map(|old| (f32::from(old.size.width), f32::from(old.size.height)));
    *guard = Some(bounds);
    previous != Some(current)
}

fn schedule_refresh(weak: WeakEntity<SetupPositionView>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |_window, cx| {
        drop(weak.update(cx, |view, cx| view.refresh_layout(cx)));
    });
}

impl SetupPositionView {
    pub(super) fn refresh_layout(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }
}
