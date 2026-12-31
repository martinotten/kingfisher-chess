//! WCAG contrast calculations for theme tokens.

use gpui::Rgba;

fn channel_luminance(channel: f32) -> f32 {
    if channel <= 0.03928 {
        return channel / 12.92;
    }
    ((channel + 0.055) / 1.055).powf(2.4)
}

/// The relative luminance of an opaque colour, as defined by WCAG 2.1.
pub(super) fn relative_luminance(color: Rgba) -> f32 {
    0.2126 * channel_luminance(color.r)
        + 0.7152 * channel_luminance(color.g)
        + 0.0722 * channel_luminance(color.b)
}

/// The contrast ratio between two colours, from 1.0 to 21.0.
pub(crate) fn contrast_ratio(first: Rgba, second: Rgba) -> f32 {
    let first = relative_luminance(first);
    let second = relative_luminance(second);
    let (lighter, darker) = if first > second {
        (first, second)
    } else {
        (second, first)
    };
    (lighter + 0.05) / (darker + 0.05)
}
