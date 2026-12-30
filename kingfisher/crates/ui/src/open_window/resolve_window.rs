//! Resolving remembered window bounds against current screens.

use gpui::{App, Bounds, Pixels, Window, WindowBounds, point, px, size};
use kingfisher_app::remember_window::{ScreenBox, WindowPlacement};

/// Converts the current displays' visible areas into screen rectangles.
pub(super) fn screens(cx: &App) -> Vec<ScreenBox> {
    cx.displays()
        .iter()
        .map(|display| {
            let bounds = display.visible_bounds();
            ScreenBox::new(
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            )
        })
        .collect()
}

/// Chooses remembered bounds when they overlap a screen, otherwise the fallback.
pub(super) fn resolve(
    placement: Option<WindowPlacement>,
    screens: &[ScreenBox],
    fallback: Bounds<Pixels>,
) -> (Bounds<Pixels>, bool) {
    match placement {
        Some(saved) if saved.fits_screens(screens) => (
            Bounds::new(
                point(px(saved.x), px(saved.y)),
                size(px(saved.width), px(saved.height)),
            ),
            saved.maximized,
        ),
        Some(saved) => (fallback, saved.maximized),
        None => (fallback, false),
    }
}

/// Converts the resolved bounds and maximized choice into a GPUI window bound.
pub(super) fn window_bounds(bounds: Bounds<Pixels>, maximized: bool) -> WindowBounds {
    if maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// Captures the current window bounds and maximized state for storing.
pub(super) fn capture(window: &Window) -> WindowPlacement {
    let (bounds, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => (bounds, false),
        WindowBounds::Maximized(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, true),
    };
    WindowPlacement::new(
        ScreenBox::new(
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        ),
        maximized || window.is_maximized(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_placement_on_a_screen_wins_and_off_screen_falls_back() {
        let screens = [ScreenBox::new(0.0, 0.0, 1920.0, 1080.0)];
        let fallback = Bounds::new(point(px(50.0), px(40.0)), size(px(1280.0), px(820.0)));
        let saved = WindowPlacement::new(ScreenBox::new(200.0, 100.0, 900.0, 700.0), true);
        let (bounds, maximized) = resolve(Some(saved), &screens, fallback);
        assert_eq!(bounds.origin, point(px(200.0), px(100.0)));
        assert_eq!(bounds.size, size(px(900.0), px(700.0)));
        assert!(maximized);
        let outside = WindowPlacement::new(ScreenBox::new(5000.0, 5000.0, 900.0, 700.0), false);
        let (bounds, maximized) = resolve(Some(outside), &screens, fallback);
        assert_eq!(bounds, fallback);
        assert!(!maximized);
        let (bounds, maximized) = resolve(None, &screens, fallback);
        assert_eq!(bounds, fallback);
        assert!(!maximized);
    }

    #[test]
    fn window_bounds_keep_maximized_as_its_own_choice() {
        let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(800.0), px(600.0)));
        assert_eq!(window_bounds(bounds, false), WindowBounds::Windowed(bounds));
        assert_eq!(window_bounds(bounds, true), WindowBounds::Maximized(bounds));
    }
}
