//! Remembering the appearance and describing it for the settings page.

use kingfisher_app::remember_choice::{Choice as Stored, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use super::{
    Accent, BoardColours, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE, ThemeMode, ThemeSettings,
};
use crate::describe_settings::{Choice, Control, Row};
use crate::translate_text::{Language, tr};

/// Key of the stored light or dark mode.
pub const MODE_KEY: &str = "apply_theme.mode";
/// Key of the stored accent colour.
pub const ACCENT_KEY: &str = "apply_theme.accent";
/// Key of the stored base font size.
pub const FONT_SIZE_KEY: &str = "apply_theme.font_size";
/// Key of the stored board colours.
pub const BOARD_COLOURS_KEY: &str = "apply_theme.board_colours";

/// One change of the appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThemeChange {
    /// Light, dark or like the system.
    Mode(ThemeMode),
    /// Colour of buttons and highlights.
    Accent(Accent),
    /// Base font size in pixels.
    FontSize(f32),
    /// Colours of the board squares.
    BoardColours(BoardColours),
    /// Back to the defaults.
    Reset,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
struct FontSize(f32);

impl Default for FontSize {
    fn default() -> Self {
        Self(DEFAULT_FONT_SIZE)
    }
}

fn font_size() -> Stored<FontSize> {
    Stored::new(FONT_SIZE_KEY, |size: &FontSize| {
        (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&size.0)
    })
}

fn any<T>(key: &str) -> Stored<T> {
    Stored::new(key, |_: &T| true)
}

impl ThemeSettings {
    /// Reads every appearance setting from its own key.
    ///
    /// The flag reports whether an invalid stored value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (mode, mode_replaced) = any(MODE_KEY).read(store);
        let (accent, accent_replaced) = any(ACCENT_KEY).read(store);
        let (font_size, font_replaced) = font_size().read(store);
        let (board_colours, board_replaced) = any(BOARD_COLOURS_KEY).read(store);
        (
            Self {
                mode,
                accent,
                base_font_size: font_size.0,
                board_colours,
            },
            mode_replaced || accent_replaced || font_replaced || board_replaced,
        )
    }

    /// Stores every appearance setting under its own key.
    ///
    /// # Errors
    ///
    /// Returns the first store or validation error.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        any(MODE_KEY).write(store, &self.mode)?;
        any(ACCENT_KEY).write(store, &self.accent)?;
        font_size().write(store, &FontSize(self.base_font_size))?;
        any(BOARD_COLOURS_KEY).write(store, &self.board_colours)
    }

    /// The settings after one change.
    #[must_use]
    pub fn changed(mut self, change: ThemeChange) -> Self {
        match change {
            ThemeChange::Mode(mode) => self.mode = mode,
            ThemeChange::Accent(accent) => self.accent = accent,
            ThemeChange::FontSize(size) => {
                self.base_font_size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
            }
            ThemeChange::BoardColours(colours) => self.board_colours = colours,
            ThemeChange::Reset => self = Self::default(),
        }
        self
    }

    /// The rows of the settings page that change the appearance.
    pub fn rows(&self, language: Language) -> Vec<Row<ThemeChange>> {
        vec![
            Row::new(
                "theme",
                tr!(language, "settings.theme"),
                tr!(language, "settings.theme.description"),
                self.mode_choices(language),
            ),
            Row::new(
                "accent",
                tr!(language, "settings.accent"),
                tr!(language, "settings.accent.description"),
                self.accent_choices(language),
            ),
            Row::new(
                "font-size",
                tr!(language, "settings.font_size"),
                tr!(language, "settings.font_size.description"),
                self.font_size_stepper(),
            ),
            Row::new(
                "board-colours",
                tr!(language, "settings.board_colours"),
                tr!(language, "settings.board_colours.description"),
                self.board_choices(language),
            ),
        ]
    }

    fn mode_choices(&self, language: Language) -> Control<ThemeChange> {
        let choices = [
            (
                "system",
                tr!(language, "settings.theme.system"),
                ThemeMode::System,
            ),
            (
                "light",
                tr!(language, "settings.theme.light"),
                ThemeMode::Light,
            ),
            (
                "dark",
                tr!(language, "settings.theme.dark"),
                ThemeMode::Dark,
            ),
        ];
        Control::Choices(Vec::from(choices.map(|(id, label, mode)| Choice {
            id,
            label,
            selected: self.mode == mode,
            change: ThemeChange::Mode(mode),
        })))
    }

    fn accent_choices(&self, language: Language) -> Control<ThemeChange> {
        let choices = [
            ("blue", tr!(language, "settings.accent.blue"), Accent::Blue),
            ("teal", tr!(language, "settings.accent.teal"), Accent::Teal),
            (
                "violet",
                tr!(language, "settings.accent.violet"),
                Accent::Violet,
            ),
        ];
        Control::Choices(Vec::from(choices.map(|(id, label, accent)| Choice {
            id,
            label,
            selected: self.accent == accent,
            change: ThemeChange::Accent(accent),
        })))
    }

    fn board_choices(&self, language: Language) -> Control<ThemeChange> {
        let choices = [
            (
                "gray",
                tr!(language, "settings.board_colours.gray"),
                BoardColours::Gray,
            ),
            (
                "sage",
                tr!(language, "settings.board_colours.sage"),
                BoardColours::Sage,
            ),
            (
                "walnut",
                tr!(language, "settings.board_colours.walnut"),
                BoardColours::Walnut,
            ),
            (
                "blue",
                tr!(language, "settings.board_colours.blue"),
                BoardColours::Blue,
            ),
        ];
        Control::Choices(Vec::from(choices.map(|(id, label, colours)| Choice {
            id,
            label,
            selected: self.board_colours == colours,
            change: ThemeChange::BoardColours(colours),
        })))
    }

    fn font_size_stepper(&self) -> Control<ThemeChange> {
        let size = self.base_font_size;
        let step = |next: f32| {
            (MIN_FONT_SIZE..=MAX_FONT_SIZE)
                .contains(&next)
                .then_some(ThemeChange::FontSize(next))
        };
        Control::Stepper {
            value: format!("{size:.0} px"),
            decrease: step(size - 1.0),
            increase: step(size + 1.0),
        }
    }
}
