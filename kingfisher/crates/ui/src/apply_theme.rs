//! Shared visual language: semantic colour tokens, spacing, text sizes and controls.
//!
//! Views read every colour and size from [`Theme`], which is stored as a GPUI global by
//! [`apply_theme`]. Controls never use literal colours.

mod build_palette;
mod compute_contrast;
mod move_focus;
mod render_button;
mod render_control;
mod render_dialog;
mod render_empty_state;
mod render_error_notice;
mod render_list_row;
mod render_panel_header;
mod render_progress_bar;
mod render_select;
mod render_tab_strip_item;
mod render_toggle;
mod render_tooltip;

pub use build_palette::{Palette, palette_for};
pub use compute_contrast::{contrast_ratio, relative_luminance};
pub use move_focus::{move_focus, move_focus_inside};
pub use render_button::{Button, ButtonKind, button, icon_button};
pub use render_control::MIN_HIT_SIZE;
pub use render_dialog::Dialog;
pub use render_empty_state::EmptyState;
pub use render_error_notice::{DismissHandler, error_notice};
pub use render_list_row::{ListRow, list_row};
pub use render_panel_header::panel_header;
pub use render_progress_bar::progress_bar;
pub use render_select::{Select, SelectOption};
pub use render_tab_strip_item::{TabStripItem, tab_strip_item};
pub use render_toggle::{Checkbox, checkbox};
pub(crate) use render_tooltip::TextTooltip;

use gpui::{App, BoxShadow, Global, StyleRefinement, Styled, px};
use serde::{Deserialize, Serialize};

/// The appearance mode chosen by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Always light.
    Light,
    /// Always dark.
    Dark,
    /// Follow the operating system preference.
    System,
}

/// The resolved appearance after following the system preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedTheme {
    /// Light colours.
    Light,
    /// Dark colours.
    Dark,
}

/// The single accent colour available for interactive elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    /// Blue accent.
    Blue,
    /// Teal accent.
    Teal,
    /// Violet accent.
    Violet,
}

/// The valid range of the base font size in pixels.
pub const MIN_FONT_SIZE: f32 = 10.0;
/// The valid range of the base font size in pixels.
pub const MAX_FONT_SIZE: f32 = 24.0;
/// The default base font size in pixels.
pub const DEFAULT_FONT_SIZE: f32 = 14.0;

/// An invalid appearance setting.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ThemeError {
    /// The base font size is outside [`MIN_FONT_SIZE`]..=[`MAX_FONT_SIZE`].
    #[error("font size out of range")]
    FontSizeOutOfRange,
}

/// The appearance settings chosen by the user.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeSettings {
    /// Light, dark or follow the system.
    pub mode: ThemeMode,
    /// The accent colour.
    pub accent: Accent,
    /// The base font size in pixels.
    pub base_font_size: f32,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            mode: ThemeMode::System,
            accent: Accent::Blue,
            base_font_size: DEFAULT_FONT_SIZE,
        }
    }
}

impl ThemeSettings {
    /// Creates validated settings.
    ///
    /// # Errors
    ///
    /// Returns [`ThemeError::FontSizeOutOfRange`] when the size is outside the allowed range.
    pub fn try_new(
        mode: ThemeMode,
        accent: Accent,
        base_font_size: f32,
    ) -> Result<Self, ThemeError> {
        if (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&base_font_size) {
            return Ok(Self {
                mode,
                accent,
                base_font_size,
            });
        }
        Err(ThemeError::FontSizeOutOfRange)
    }
}

/// Spacing scale in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// Extra small space.
    pub xs: f32,
    /// Small space.
    pub sm: f32,
    /// Medium space.
    pub md: f32,
    /// Large space.
    pub lg: f32,
    /// Extra large space.
    pub xl: f32,
}

/// Corner radius scale in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius {
    /// Extra small radius.
    pub xs: f32,
    /// Small radius.
    pub sm: f32,
    /// Medium radius.
    pub md: f32,
    /// Large radius.
    pub lg: f32,
    /// Pill radius.
    pub full: f32,
}

/// Text sizes in pixels derived from the base font size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSizes {
    /// Smallest text.
    pub xs: f32,
    /// Secondary text.
    pub sm: f32,
    /// Base text.
    pub md: f32,
    /// Large text.
    pub lg: f32,
    /// Extra large text.
    pub xl: f32,
}

impl TextSizes {
    fn from_base(base: f32) -> Self {
        Self {
            xs: (base - 2.0).max(8.0),
            sm: (base - 1.0).max(9.0),
            md: base,
            lg: base + 2.0,
            xl: base + 6.0,
        }
    }
}

/// The resolved theme shared by every view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The chosen mode.
    pub mode: ThemeMode,
    /// The resolved light or dark appearance.
    pub resolved: ResolvedTheme,
    /// The accent choice.
    pub accent: Accent,
    /// The base font size in pixels.
    pub base_font_size: f32,
    /// Semantic colour tokens.
    pub palette: Palette,
    /// Spacing scale.
    pub spacing: Spacing,
    /// Corner radius scale.
    pub radius: Radius,
    /// Text sizes.
    pub text: TextSizes,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self::from_settings(ThemeSettings::default(), false)
    }
}

impl Theme {
    /// Resolves settings against the system preference.
    pub fn from_settings(settings: ThemeSettings, system_dark: bool) -> Self {
        let resolved = match (settings.mode, system_dark) {
            (ThemeMode::Light, _) => ResolvedTheme::Light,
            (ThemeMode::Dark, _) | (ThemeMode::System, true) => ResolvedTheme::Dark,
            (ThemeMode::System, false) => ResolvedTheme::Light,
        };
        Self {
            mode: settings.mode,
            resolved,
            accent: settings.accent,
            base_font_size: settings.base_font_size,
            palette: palette_for(resolved, settings.accent),
            spacing: Spacing {
                xs: 4.0,
                sm: 8.0,
                md: 12.0,
                lg: 16.0,
                xl: 24.0,
            },
            radius: Radius {
                xs: 2.0,
                sm: 4.0,
                md: 8.0,
                lg: 12.0,
                full: 999.0,
            },
            text: TextSizes::from_base(settings.base_font_size),
        }
    }

    /// Returns the installed theme, or the default theme before one is installed.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// Whether the resolved appearance is dark.
    pub fn is_dark(&self) -> bool {
        self.resolved == ResolvedTheme::Dark
    }
}

/// Applies the theme globally so every view sees it.
pub fn apply_theme(cx: &mut App, settings: ThemeSettings, system_dark: bool) {
    cx.set_global(Theme::from_settings(settings, system_dark));
}

/// Width of the focus ring in pixels.
const FOCUS_RING_WIDTH: f32 = 2.0;

/// Draws the shared focus ring inside the element.
///
/// The ring takes no room. A wider border would move the neighbours while the
/// mouse button is down, and the click would then miss its target.
pub(crate) fn apply_focus(style: StyleRefinement, theme: &Theme) -> StyleRefinement {
    let ring = theme.palette.focus_ring;
    let shadow = BoxShadow::new(px(0.0), px(0.0), ring.into())
        .spread_radius(px(FOCUS_RING_WIDTH))
        .inset();
    style.border_color(ring).shadow(vec![shadow])
}

#[cfg(test)]
mod tests;
