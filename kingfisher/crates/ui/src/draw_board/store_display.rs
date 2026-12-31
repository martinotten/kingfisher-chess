//! Stored board display preferences, one key per setting.

use gpui::{App, Global};
use kingfisher_app::remember_choice::{Choice, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use super::Coordinates;
use crate::describe_settings::{Choice as OptionChoice, Control, Row, Section};
use crate::translate_text::{Language, tr};

/// Key of the coordinate label mode.
pub const COORDINATES_KEY: &str = "draw_board.coordinates";
/// Key of the legal destination marker switch.
pub const LEGAL_MOVES_KEY: &str = "draw_board.legal_moves";
/// Key of the last-move highlight switch.
pub const LAST_MOVE_KEY: &str = "draw_board.last_move";
/// Key of the arrow display switch.
pub const ARROWS_KEY: &str = "draw_board.arrows";

/// How much of a board's move guidance is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardDisplay {
    /// Coordinate label mode.
    pub coordinates: Coordinates,
    /// Show legal destination dots and rings.
    pub legal_moves: bool,
    /// Highlight the squares of the last move.
    pub last_move: bool,
    /// Draw arrows.
    pub arrows: bool,
}

impl Default for BoardDisplay {
    fn default() -> Self {
        Self {
            coordinates: Coordinates::Inside,
            legal_moves: true,
            last_move: true,
            arrows: true,
        }
    }
}

impl Global for BoardDisplay {}

fn coordinates_choice() -> Choice<Coordinates> {
    Choice::new(COORDINATES_KEY, |_: &Coordinates| true)
}

fn legal_moves_choice() -> Choice<bool> {
    Choice::new(LEGAL_MOVES_KEY, |_: &bool| true)
}

fn last_move_choice() -> Choice<bool> {
    Choice::new(LAST_MOVE_KEY, |_: &bool| true)
}

fn arrows_choice() -> Choice<bool> {
    Choice::new(ARROWS_KEY, |_: &bool| true)
}

impl BoardDisplay {
    /// Reads every board display setting from its own key.
    ///
    /// The flag reports whether any invalid stored value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (coordinates, coordinates_replaced) = coordinates_choice().read(store);
        let (legal_moves, legal_replaced) = legal_moves_choice().read(store);
        let (last_move, last_replaced) = last_move_choice().read(store);
        let (arrows, arrows_replaced) = arrows_choice().read(store);
        (
            Self {
                coordinates,
                legal_moves,
                last_move,
                arrows,
            },
            coordinates_replaced || legal_replaced || last_replaced || arrows_replaced,
        )
    }

    /// Stores every board display setting under its own key.
    ///
    /// # Errors
    ///
    /// Returns the first store error.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        coordinates_choice().write(store, &self.coordinates)?;
        legal_moves_choice().write(store, &self.legal_moves)?;
        last_move_choice().write(store, &self.last_move)?;
        arrows_choice().write(store, &self.arrows)
    }

    /// The installed display preferences.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }
}

/// Installs the board display preferences globally.
pub fn apply_display(cx: &mut App, display: BoardDisplay) {
    cx.set_global(display);
}

/// Returns the installed board display preferences.
pub fn current_display(cx: &App) -> BoardDisplay {
    BoardDisplay::current(cx)
}

fn coordinates_id(coordinates: Coordinates) -> &'static str {
    match coordinates {
        Coordinates::Off => "off",
        Coordinates::Inside => "inside",
        Coordinates::Outside => "outside",
    }
}

/// Builds the board display rows owned by the board module.
pub fn settings_section(cx: &App) -> Section {
    let language = Language::current(cx);
    let display = BoardDisplay::current(cx);
    let options = vec![
        OptionChoice::new("off", tr!(language, "settings.coordinates.off")),
        OptionChoice::new("inside", tr!(language, "settings.coordinates.inside")),
        OptionChoice::new("outside", tr!(language, "settings.coordinates.outside")),
    ];
    Section::new(
        "appearance",
        tr!(language, "settings.section.appearance"),
        tr!(language, "settings.section.appearance.description"),
    )
    .words(&[
        "board", "coordinates", "legal", "moves", "dots", "last", "highlight", "arrows",
        "brett", "koordinaten", "zuege", "züge", "punkte", "letzter", "pfeile",
    ])
    .row(
        Row::new(
            "coordinates",
            tr!(language, "settings.coordinates"),
            tr!(language, "settings.coordinates.description"),
            Control::Choices {
                options,
                selected: Some(coordinates_id(display.coordinates).to_owned()),
                action: "board.coordinates",
            },
        )
        .words(&["coordinates", "edge", "all", "koordinaten", "rand"]),
    )
    .row(
        Row::new(
            "legal-move-dots",
            tr!(language, "settings.legal_moves"),
            tr!(language, "settings.legal_moves.description"),
            Control::Toggle {
                checked: display.legal_moves,
                action: "board.legal_moves",
            },
        )
        .words(&["legal", "moves", "dots", "destinations", "zuege", "züge", "punkte"]),
    )
    .row(
        Row::new(
            "last-move",
            tr!(language, "settings.last_move"),
            tr!(language, "settings.last_move.description"),
            Control::Toggle {
                checked: display.last_move,
                action: "board.last_move",
            },
        )
        .words(&["last", "move", "highlight", "letzter", "zug"]),
    )
    .row(
        Row::new(
            "arrows",
            tr!(language, "settings.arrows"),
            tr!(language, "settings.arrows.description"),
            Control::Toggle {
                checked: display.arrows,
                action: "board.arrows",
            },
        )
        .words(&["arrows", "pfeile"]),
    )
}

#[cfg(test)]
mod tests {
    use kingfisher_app::remember_choice::MemoryStore;

    use super::*;

    #[test]
    fn board_display_loads_and_saves_each_key() {
        let store = MemoryStore::new();
        let (loaded, replaced) = BoardDisplay::load(&store);
        assert!(!replaced);
        assert_eq!(loaded, BoardDisplay::default());
        let custom = BoardDisplay {
            coordinates: Coordinates::Outside,
            legal_moves: false,
            last_move: false,
            arrows: false,
        };
        custom.save(&store).unwrap();
        assert_eq!(store.read(COORDINATES_KEY).as_deref(), Some("\"outside\""));
        assert_eq!(store.read(LEGAL_MOVES_KEY).as_deref(), Some("false"));
        assert_eq!(store.read(LAST_MOVE_KEY).as_deref(), Some("false"));
        assert_eq!(store.read(ARROWS_KEY).as_deref(), Some("false"));
        let (loaded, replaced) = BoardDisplay::load(&store);
        assert!(!replaced);
        assert_eq!(loaded, custom);
    }

    #[test]
    fn invalid_board_display_values_fall_back_with_a_flag() {
        let store = MemoryStore::new();
        store.write(COORDINATES_KEY, "\"diagonal\"").unwrap();
        let (loaded, replaced) = BoardDisplay::load(&store);
        assert!(replaced);
        assert_eq!(loaded.coordinates, Coordinates::Inside);
        let store = MemoryStore::new();
        store.write(LEGAL_MOVES_KEY, "\"yes\"").unwrap();
        let (loaded, replaced) = BoardDisplay::load(&store);
        assert!(replaced);
        assert!(loaded.legal_moves);
    }

    #[gpui::test]
    fn board_display_global_defaults_and_applies(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            assert_eq!(current_display(cx), BoardDisplay::default());
            let custom = BoardDisplay {
                coordinates: Coordinates::Off,
                legal_moves: false,
                last_move: false,
                arrows: false,
            };
            apply_display(cx, custom);
            assert_eq!(current_display(cx), custom);
        });
    }
}
