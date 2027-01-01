//! Shared visual language: semantic colour tokens, spacing, text sizes and controls.
//!
//! Views read every colour and size from [`Theme`], which is stored as a GPUI global by
//! [`apply_theme`]. Controls never use literal colours.

mod build_palette;
#[cfg(test)]
mod compute_contrast;
mod draw_icon;
mod move_focus;
mod render_button;
mod render_control;
mod render_dialog;
mod render_empty_state;
mod render_error_notice;
mod render_list_row;
mod render_menu;
mod render_panel_header;
mod render_progress_bar;
mod render_select;
mod render_toggle;
mod render_tooltip;
mod store_settings;

#[cfg(test)]
mod read_selection;

pub use build_palette::{Palette, palette_with_board};
#[cfg(test)]
pub(crate) use compute_contrast::contrast_ratio;
pub use draw_icon::{Icon, IconAssets};
pub use move_focus::{move_focus, move_focus_inside};
#[cfg(test)]
pub(crate) use read_selection::selected_labels;
pub use render_button::{Button, ButtonKind, button};
pub use render_control::MIN_HIT_SIZE;
pub(crate) use render_control::{hover_choice, hover_move};
pub use render_dialog::Dialog;
pub(crate) use render_dialog::dialog_backdrop;
pub use render_empty_state::EmptyState;
pub use render_error_notice::{DismissHandler, error_notice};
pub use render_list_row::ListRow;
pub use render_menu::{ActionMenu, MenuAction, MenuPlace};
pub use render_panel_header::panel_header;
pub use render_progress_bar::progress_bar;
pub use render_select::{Select, SelectOption};
pub use render_toggle::{Checkbox, checkbox};
pub(crate) use render_tooltip::TextTooltip;
pub use store_settings::{ACCENT_KEY, BOARD_COLOURS_KEY, FONT_SIZE_KEY, MODE_KEY, ThemeChange};

use gpui::{App, BoxShadow, Global, StyleRefinement, Styled, px};
use serde::{Deserialize, Serialize};

/// The appearance mode chosen by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Always light.
    Light,
    /// Always dark.
    Dark,
    /// Follow the operating system preference.
    #[default]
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    /// Blue accent.
    #[default]
    Blue,
    /// Teal accent.
    Teal,
    /// Violet accent.
    Violet,
}

/// The board square colour scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardColours {
    /// Neutral gray squares.
    Gray,
    /// Soft sage green squares.
    Sage,
    /// Warm walnut wooden squares.
    #[default]
    Walnut,
    /// Calm blue squares.
    Blue,
}

impl BoardColours {
    /// Colour pair for each scheme.
    pub(crate) fn colors(self) -> (u32, u32) {
        match self {
            Self::Gray => (0xE9ECEF, 0x868E96),
            Self::Sage => (0xEEEEDA, 0x79968C),
            Self::Walnut => (0xF0D9B5, 0xB58863),
            Self::Blue => (0xE1EAF2, 0x7192B1),
        }
    }
}

/// The valid range of the base font size in pixels.
pub const MIN_FONT_SIZE: f32 = 10.0;
/// The valid range of the base font size in pixels.
pub const MAX_FONT_SIZE: f32 = 24.0;
/// The default base font size in pixels.
pub const DEFAULT_FONT_SIZE: f32 = 14.0;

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
    /// The board square colour scheme.
    pub board_colours: BoardColours,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            mode: ThemeMode::System,
            accent: Accent::Blue,
            base_font_size: DEFAULT_FONT_SIZE,
            board_colours: BoardColours::Walnut,
        }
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
    /// The name of the app on the start page.
    pub display: f32,
}

impl TextSizes {
    fn from_base(base: f32) -> Self {
        Self {
            xs: (base - 2.0).max(8.0),
            sm: (base - 1.0).max(9.0),
            md: base,
            lg: base + 2.0,
            xl: base + 6.0,
            display: base * 2.0,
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
    /// The board square colour scheme.
    pub board_colours: BoardColours,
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
    /// A height or width that holds text, grown with a larger text size.
    pub fn grow(&self, size: f32) -> f32 {
        size * (self.base_font_size / DEFAULT_FONT_SIZE).max(1.0)
    }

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
            board_colours: settings.board_colours,
            palette: build_palette::palette_with_board(
                resolved,
                settings.accent,
                settings.board_colours,
            ),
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

/// Leaves room for the focus ring around the rows of a list, which would cover it.
///
/// The room lies outside, so that the rows stay in line with their header. The list has to
/// stretch over its parent and must not have a width of its own.
pub(crate) fn surround_rows<E: Styled>(list: E) -> E {
    list.mx(px(-FOCUS_RING_WIDTH)).p(px(FOCUS_RING_WIDTH))
}

#[cfg(test)]
mod tests;
