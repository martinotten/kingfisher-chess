//! Remembered window size, place and maximized choice.

use serde::{Deserialize, Serialize};

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

/// Key of the remembered window placement.
pub const WINDOW_PLACEMENT_KEY: &str = "open_window.window_placement";

/// A rectangle in logical window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenBox {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
}

impl ScreenBox {
    /// Creates a screen rectangle.
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Window bounds remembered between starts.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    /// Left edge of the restore bounds.
    pub x: f32,
    /// Top edge of the restore bounds.
    pub y: f32,
    /// Window width.
    pub width: f32,
    /// Window height.
    pub height: f32,
    /// Whether the window was maximized.
    pub maximized: bool,
}

impl WindowPlacement {
    /// Creates a remembered placement from a bounds box and maximized choice.
    pub fn new(bounds: ScreenBox, maximized: bool) -> Self {
        Self {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
            maximized,
        }
    }

    /// Whether this window box overlaps at least one screen.
    pub fn fits_screens(&self, screens: &[ScreenBox]) -> bool {
        let valid = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite());
        if !valid || self.width <= 0.0 || self.height <= 0.0 {
            return false;
        }
        screens.iter().any(|screen| {
            screen.width > 0.0
                && screen.height > 0.0
                && self.x < screen.x + screen.width
                && self.x + self.width > screen.x
                && self.y < screen.y + screen.height
                && self.y + self.height > screen.y
        })
    }
}

/// Reads the stored placement, replacing an unreadable or invalid value with `None`.
pub fn load(store: &dyn ChoiceStore) -> (Option<WindowPlacement>, bool) {
    Choice::new(WINDOW_PLACEMENT_KEY, |value: &Option<WindowPlacement>| {
        value.as_ref().is_none_or(valid)
    })
    .read(store)
}

/// Stores the placement.
///
/// # Errors
///
/// Returns a [`StoreError`] when the value is invalid or cannot be written.
pub fn save(store: &dyn ChoiceStore, placement: WindowPlacement) -> Result<(), StoreError> {
    Choice::new(WINDOW_PLACEMENT_KEY, |value: &Option<WindowPlacement>| {
        value.as_ref().is_none_or(valid)
    })
    .write(store, &Some(placement))
}

fn valid(placement: &WindowPlacement) -> bool {
    [placement.x, placement.y, placement.width, placement.height]
        .iter()
        .all(|value| value.is_finite() && value.abs() <= 100_000.0)
        && placement.width > 0.0
        && placement.height > 0.0
}

/// Key of the remembered left-bar visibility.
pub const SIDEBAR_VISIBLE_KEY: &str = "remember_window.sidebar_visible";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct SidebarVisible(bool);

impl Default for SidebarVisible {
    fn default() -> Self {
        Self(true)
    }
}

/// Reads whether the left bar was visible; missing values default to shown.
pub fn load_sidebar_visible(store: &dyn ChoiceStore) -> (bool, bool) {
    let (value, replaced) = Choice::new(SIDEBAR_VISIBLE_KEY, |_: &SidebarVisible| true).read(store);
    (value.0, replaced)
}

/// Stores whether the left bar is visible.
///
/// # Errors
///
/// Returns a [`StoreError`] when the store refuses the write.
pub fn save_sidebar_visible(store: &dyn ChoiceStore, visible: bool) -> Result<(), StoreError> {
    Choice::new(SIDEBAR_VISIBLE_KEY, |_: &SidebarVisible| true)
        .write(store, &SidebarVisible(visible))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remember_choice::MemoryStore;

    #[test]
    fn placement_round_trips_and_invalid_values_reset_to_none() {
        let store = MemoryStore::new();
        assert_eq!(load(&store), (None, false));
        let placement = WindowPlacement::new(ScreenBox::new(100.0, 50.0, 1280.0, 820.0), true);
        save(&store, placement).unwrap();
        assert_eq!(load(&store), (Some(placement), false));
        for raw in [
            "not json",
            r#"{"x":0,"y":0,"width":0,"height":10,"maximized":false}"#,
            r#"{"x":0,"y":0,"width":10,"height":10,"maximized":"yes"}"#,
        ] {
            store.write(WINDOW_PLACEMENT_KEY, raw).unwrap();
            assert_eq!(load(&store), (None, true), "{raw}");
        }
    }

    #[test]
    fn placement_fits_only_when_it_overlaps_a_screen() {
        let screens = [ScreenBox::new(0.0, 0.0, 1920.0, 1080.0)];
        assert!(
            WindowPlacement::new(ScreenBox::new(100.0, 100.0, 800.0, 600.0), false)
                .fits_screens(&screens)
        );
        assert!(
            WindowPlacement::new(ScreenBox::new(1820.0, 100.0, 800.0, 600.0), false)
                .fits_screens(&screens)
        );
        assert!(
            !WindowPlacement::new(ScreenBox::new(2000.0, 100.0, 800.0, 600.0), false)
                .fits_screens(&screens)
        );
        assert!(
            !WindowPlacement::new(ScreenBox::new(-900.0, 100.0, 800.0, 600.0), false)
                .fits_screens(&screens)
        );
        assert!(
            !WindowPlacement::new(ScreenBox::new(100.0, -700.0, 800.0, 600.0), false)
                .fits_screens(&screens)
        );
        assert!(
            !WindowPlacement::new(ScreenBox::new(f32::NAN, 0.0, 800.0, 600.0), false)
                .fits_screens(&screens)
        );
        assert!(
            !WindowPlacement::new(ScreenBox::new(0.0, 0.0, 0.0, 600.0), false)
                .fits_screens(&screens)
        );
        assert!(
            !WindowPlacement::new(ScreenBox::new(0.0, 0.0, 800.0, 600.0), false).fits_screens(&[])
        );
    }

    #[test]
    fn sidebar_visibility_round_trips_and_defaults_to_visible() {
        let store = MemoryStore::new();
        assert_eq!(load_sidebar_visible(&store), (true, false));
        save_sidebar_visible(&store, false).unwrap();
        assert_eq!(load_sidebar_visible(&store), (false, false));
        store.write(SIDEBAR_VISIBLE_KEY, "{").unwrap();
        assert_eq!(load_sidebar_visible(&store), (true, true));
    }
}
