//! What a board shows besides the pieces, remembered with one key per setting.

use gpui::{App, Global};
use kingfisher_app::remember_choice::{Choice as Stored, ChoiceStore, StoreError};

use super::Coordinates;
use crate::describe_settings::{Choice, Control, Row};
use crate::translate_text::{Language, tr};

/// Key of the coordinate label mode.
pub const COORDINATES_KEY: &str = "draw_board.coordinates";
/// Key of the legal destination marker switch.
pub const LEGAL_MOVES_KEY: &str = "draw_board.legal_moves";
/// Key of the last-move highlight switch.
pub const LAST_MOVE_KEY: &str = "draw_board.last_move";
/// Key of the arrow display switch.
pub const ARROWS_KEY: &str = "draw_board.arrows";
/// Key of the evaluation bar and engine arrow switch.
pub const EVALUATION_KEY: &str = "draw_board.evaluation";

/// How much of a board's move guidance is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardDisplay {
    /// Coordinate label mode.
    pub coordinates: Coordinates,
    /// Show legal destination dots and rings.
    pub legal_moves: bool,
    /// Highlight the squares of the last move.
    pub last_move: bool,
    /// Draw arrows.
    pub arrows: bool,
    /// Show the evaluation bar and the arrows of the engines.
    pub evaluation: bool,
}

impl Default for BoardDisplay {
    fn default() -> Self {
        Self {
            coordinates: Coordinates::Inside,
            legal_moves: true,
            last_move: true,
            arrows: true,
            evaluation: true,
        }
    }
}

impl Global for BoardDisplay {}

/// One change of what a board shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardChange {
    /// Where files and ranks are labelled.
    Coordinates(Coordinates),
    /// Dots on the squares a selected piece can reach.
    LegalMoves(bool),
    /// Highlight of the last move.
    LastMove(bool),
    /// Arrows.
    Arrows(bool),
    /// Evaluation bar and arrows of the engines.
    Evaluation(bool),
    /// Back to the defaults.
    Reset,
}

/// A switch that is on until it is turned off.
fn shown(key: &str, store: &dyn ChoiceStore) -> (bool, bool) {
    let (chosen, replaced) = Stored::new(key, |_: &Option<bool>| true).read(store);
    (chosen.unwrap_or(true), replaced)
}

fn save_shown(key: &str, store: &dyn ChoiceStore, on: bool) -> Result<(), StoreError> {
    Stored::new(key, |_: &Option<bool>| true).write(store, &Some(on))
}

impl BoardDisplay {
    /// Reads every board display setting from its own key.
    ///
    /// The flag reports whether an invalid stored value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (coordinates, coordinates_replaced) =
            Stored::new(COORDINATES_KEY, |_: &Coordinates| true).read(store);
        let (legal_moves, legal_replaced) = shown(LEGAL_MOVES_KEY, store);
        let (last_move, last_replaced) = shown(LAST_MOVE_KEY, store);
        let (arrows, arrows_replaced) = shown(ARROWS_KEY, store);
        let (evaluation, evaluation_replaced) = shown(EVALUATION_KEY, store);
        (
            Self {
                coordinates,
                legal_moves,
                last_move,
                arrows,
                evaluation,
            },
            coordinates_replaced
                || legal_replaced
                || last_replaced
                || arrows_replaced
                || evaluation_replaced,
        )
    }

    /// Stores every board display setting under its own key.
    ///
    /// # Errors
    ///
    /// Returns the first store error.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        Stored::new(COORDINATES_KEY, |_: &Coordinates| true).write(store, &self.coordinates)?;
        save_shown(LEGAL_MOVES_KEY, store, self.legal_moves)?;
        save_shown(LAST_MOVE_KEY, store, self.last_move)?;
        save_shown(ARROWS_KEY, store, self.arrows)?;
        save_shown(EVALUATION_KEY, store, self.evaluation)
    }

    /// Makes all boards use these settings.
    pub fn apply(self, cx: &mut App) {
        cx.set_global(self);
    }

    /// The settings all boards use.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// The settings after one change.
    #[must_use]
    pub fn changed(mut self, change: BoardChange) -> Self {
        match change {
            BoardChange::Coordinates(coordinates) => self.coordinates = coordinates,
            BoardChange::LegalMoves(on) => self.legal_moves = on,
            BoardChange::LastMove(on) => self.last_move = on,
            BoardChange::Arrows(on) => self.arrows = on,
            BoardChange::Evaluation(on) => self.evaluation = on,
            BoardChange::Reset => self = Self::default(),
        }
        self
    }

    /// The rows of the settings page that change the boards.
    pub fn rows(&self, language: Language) -> Vec<Row<BoardChange>> {
        let toggle = |on: bool, change: fn(bool) -> BoardChange| Control::Toggle {
            on,
            change: change(!on),
        };
        vec![
            Row::new(
                "coordinates",
                tr!(language, "settings.coordinates"),
                tr!(language, "settings.coordinates.description"),
                self.coordinate_choices(language),
            ),
            Row::new(
                "legal-moves",
                tr!(language, "settings.legal_moves"),
                tr!(language, "settings.legal_moves.description"),
                toggle(self.legal_moves, BoardChange::LegalMoves),
            ),
            Row::new(
                "last-move",
                tr!(language, "settings.last_move"),
                tr!(language, "settings.last_move.description"),
                toggle(self.last_move, BoardChange::LastMove),
            ),
            Row::new(
                "arrows",
                tr!(language, "settings.arrows"),
                tr!(language, "settings.arrows.description"),
                toggle(self.arrows, BoardChange::Arrows),
            ),
            Row::new(
                "evaluation",
                tr!(language, "settings.evaluation"),
                tr!(language, "settings.evaluation.description"),
                toggle(self.evaluation, BoardChange::Evaluation),
            ),
        ]
    }

    fn coordinate_choices(&self, language: Language) -> Control<BoardChange> {
        let choices = [
            (
                "off",
                tr!(language, "settings.coordinates.off"),
                Coordinates::Off,
            ),
            (
                "inside",
                tr!(language, "settings.coordinates.inside"),
                Coordinates::Inside,
            ),
            (
                "outside",
                tr!(language, "settings.coordinates.outside"),
                Coordinates::Outside,
            ),
        ];
        Control::Choices(Vec::from(choices.map(|(id, label, coordinates)| Choice {
            id,
            label,
            selected: self.coordinates == coordinates,
            change: BoardChange::Coordinates(coordinates),
        })))
    }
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
            evaluation: false,
        };
        custom.save(&store).unwrap();
        assert_eq!(store.read(COORDINATES_KEY).as_deref(), Some("\"outside\""));
        assert_eq!(store.read(LEGAL_MOVES_KEY).as_deref(), Some("false"));
        assert_eq!(store.read(LAST_MOVE_KEY).as_deref(), Some("false"));
        assert_eq!(store.read(ARROWS_KEY).as_deref(), Some("false"));
        assert_eq!(store.read(EVALUATION_KEY).as_deref(), Some("false"));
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
            assert_eq!(BoardDisplay::current(cx), BoardDisplay::default());
            let custom = BoardDisplay {
                coordinates: Coordinates::Off,
                legal_moves: false,
                last_move: false,
                arrows: false,
                evaluation: false,
            };
            custom.apply(cx);
            assert_eq!(BoardDisplay::current(cx), custom);
        });
    }
}
