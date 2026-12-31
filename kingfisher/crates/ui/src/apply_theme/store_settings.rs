//! Appearance settings storage and the section supplied by this module.

use gpui::App;
use kingfisher_app::remember_choice::{Choice, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use super::{
    Accent, BoardColours, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE, Theme, ThemeMode,
    ThemeSettings,
};
use crate::describe_settings::{Choice as OptionChoice, Control, Row, Section};
use crate::translate_text::{Language, tr};

/// Key of the stored appearance mode.
pub const MODE_KEY: &str = "apply_theme.mode";
/// Key of the stored accent colour.
pub const ACCENT_KEY: &str = "apply_theme.accent";
/// Key of the stored base font size.
pub const FONT_SIZE_KEY: &str = "apply_theme.font_size";
/// Key of the stored board colour scheme.
pub const BOARD_COLOURS_KEY: &str = "apply_theme.board_colours";

fn mode_choice() -> Choice<ThemeMode> {
    Choice::new(MODE_KEY, |_: &ThemeMode| true)
}

fn accent_choice() -> Choice<Accent> {
    Choice::new(ACCENT_KEY, |_: &Accent| true)
}

fn board_colours_choice() -> Choice<BoardColours> {
    Choice::new(BOARD_COLOURS_KEY, |_: &BoardColours| true)
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
struct FontSize(f32);

impl Default for FontSize {
    fn default() -> Self {
        Self(DEFAULT_FONT_SIZE)
    }
}

impl PartialEq for FontSize {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

fn font_size_valid(value: &FontSize) -> bool {
    value.0.is_finite() && (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&value.0)
}

impl ThemeSettings {
    /// Reads every appearance setting from its own key.
    ///
    /// The flag reports whether any stored value was replaced by its default.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (mode, mode_replaced) = mode_choice().read(store);
        let (accent, accent_replaced) = accent_choice().read(store);
        let (font_size, font_replaced) = Choice::new(FONT_SIZE_KEY, font_size_valid).read(store);
        let (board_colours, board_replaced) = board_colours_choice().read(store);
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
        mode_choice().write(store, &self.mode)?;
        accent_choice().write(store, &self.accent)?;
        let font_size = FontSize(self.base_font_size);
        if !font_size_valid(&font_size) {
            return Err(StoreError::Invalid);
        }
        Choice::new(FONT_SIZE_KEY, font_size_valid).write(store, &font_size)?;
        board_colours_choice().write(store, &self.board_colours)
    }

    /// Whether every appearance key is present in `store`.
    pub fn is_stored(store: &dyn ChoiceStore) -> bool {
        [MODE_KEY, ACCENT_KEY, FONT_SIZE_KEY, BOARD_COLOURS_KEY]
            .into_iter()
            .all(|key| store.read(key).is_some())
    }
}

fn mode_id(mode: ThemeMode) -> String {
    match mode {
        ThemeMode::System => "system",
        ThemeMode::Light => "light",
        ThemeMode::Dark => "dark",
    }
    .to_owned()
}

fn accent_id(accent: Accent) -> String {
    match accent {
        Accent::Blue => "blue",
        Accent::Teal => "teal",
        Accent::Violet => "violet",
    }
    .to_owned()
}

/// Builds the Appearance section rows owned by the theme module.
pub fn settings_section(cx: &App) -> Section {
    let language = Language::current(cx);
    let theme = Theme::current(cx);
    let theme_options = vec![
        OptionChoice::new("system", tr!(language, "settings.theme.system")),
        OptionChoice::new("light", tr!(language, "settings.theme.light")),
        OptionChoice::new("dark", tr!(language, "settings.theme.dark")),
    ];
    let accent_options = vec![
        OptionChoice::new("blue", tr!(language, "settings.accent.blue")),
        OptionChoice::new("teal", tr!(language, "settings.accent.teal")),
        OptionChoice::new("violet", tr!(language, "settings.accent.violet")),
    ];
    let board_options = vec![
        OptionChoice::new("gray", tr!(language, "settings.board_colours.gray")),
        OptionChoice::new("sage", tr!(language, "settings.board_colours.sage")),
        OptionChoice::new("walnut", tr!(language, "settings.board_colours.walnut")),
        OptionChoice::new("blue", tr!(language, "settings.board_colours.blue")),
    ];
    let selected_board = theme.board_colours.id().to_owned();
    Section::new(
        "appearance",
        tr!(language, "settings.section.appearance"),
        tr!(language, "settings.section.appearance.description"),
    )
    .words(&[
        "appearance", "theme", "mode", "dark", "light", "system", "accent", "colour", "color",
        "font", "size", "board", "erscheinungsbild", "dunkel", "hell", "akzent", "schrift",
        "groesse", "größe", "brett", "farben",
    ])
    .row(
        Row::new(
            "app-theme",
            tr!(language, "settings.theme"),
            tr!(language, "settings.theme.description"),
            Control::Choices {
                options: theme_options,
                selected: Some(mode_id(theme.mode)),
                action: "theme.mode",
            },
        )
        .words(&["dark", "light", "system", "dunkel", "hell"]),
    )
    .row(
        Row::new(
            "accent",
            tr!(language, "settings.accent"),
            tr!(language, "settings.accent.description"),
            Control::Choices {
                options: accent_options,
                selected: Some(accent_id(theme.accent)),
                action: "theme.accent",
            },
        )
        .words(&["colour", "farbe", "blau", "teal", "violett"]),
    )
    .row(
        Row::new(
            "font-size",
            tr!(language, "settings.font_size"),
            tr!(language, "settings.font_size.description"),
            Control::Stepper {
                value: format!("{} px", theme.base_font_size.round() as i32),
                decrease: "theme.font_size.decrease",
                increase: "theme.font_size.increase",
            },
        )
        .words(&["font", "text", "size", "schrift", "groesse", "größe"]),
    )
    .row(
        Row::new(
            "board-colours",
            tr!(language, "settings.board_colours"),
            tr!(language, "settings.board_colours.description"),
            Control::Choices {
                options: board_options,
                selected: Some(selected_board),
                action: "theme.board_colours",
            },
        )
        .words(&["board", "colours", "colors", "brett", "farben"]),
    )
}
