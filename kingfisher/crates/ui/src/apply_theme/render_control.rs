//! Shared geometry and keyboard helpers for controls.

use gpui::{KeyDownEvent, StyleRefinement, Styled};

use super::{Theme, apply_focus};

/// The smallest allowed target for a pointer or keyboard control, in pixels.
pub const MIN_HIT_SIZE: f32 = 24.0;

pub(crate) fn focus_ring(
    theme: Theme,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement + 'static {
    move |style| apply_focus(style, &theme)
}

/// The look of a row or tab under the pointer.
///
/// A selected one keeps its colour, because its light text needs that ground.
pub(crate) fn hover_choice(
    theme: Theme,
    selected: bool,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement + 'static {
    move |style| {
        style.bg(if selected {
            theme.palette.selection
        } else {
            theme.palette.panel_hover
        })
    }
}

/// The look of a move under the pointer. The one on the board stays marked.
pub(crate) fn hover_move(
    theme: Theme,
    on_board: bool,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement + 'static {
    move |style| {
        style.bg(if on_board {
            theme.palette.current
        } else {
            theme.palette.panel_hover
        })
    }
}

pub(crate) fn is_activation(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
        && !event.keystroke.modifiers.modified()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selected_choice_keeps_its_colour_under_the_pointer() {
        let theme = Theme::default();
        let ground =
            |selected| hover_choice(theme, selected)(StyleRefinement::default()).background;
        assert_eq!(ground(true), Some(theme.palette.selection.into()));
        assert_eq!(ground(false), Some(theme.palette.panel_hover.into()));
    }
}
