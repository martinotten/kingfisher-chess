//! Shared geometry and keyboard helpers for controls.

use gpui::{KeyDownEvent, StyleRefinement};

use super::{Theme, apply_focus};

/// The smallest allowed target for a pointer or keyboard control, in pixels.
pub const MIN_HIT_SIZE: f32 = 24.0;

pub(crate) fn focus_ring(
    theme: Theme,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement + 'static {
    move |style| apply_focus(style, &theme)
}

pub(crate) fn is_activation(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
        && !event.keystroke.modifiers.modified()
}
