//! How the pieces are written in moves: with letters or as small figures.
//!
//! Only what is drawn follows the choice. Files, copied games and typed moves always use the
//! letters of the PGN standard.

use gpui::{App, Global};
use kingfisher_app::remember_choice::{Choice as Stored, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use crate::describe_settings::{Choice, Control, Row};
use crate::translate_text::{Language, tr};

/// Key of the way pieces are written.
pub const PIECE_NAMES_KEY: &str = "write_moves.pieces";

/// How the pieces are written in moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceNames {
    /// K, Q, R, B and N.
    #[default]
    Letters,
    /// ♔, ♕, ♖, ♗ and ♘.
    Figures,
}

impl Global for PieceNames {}

impl PieceNames {
    /// Reads the choice. The flag reports whether an invalid value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        Stored::new(PIECE_NAMES_KEY, |_: &Self| true).read(store)
    }

    /// Stores the choice.
    ///
    /// # Errors
    ///
    /// Returns the store error.
    pub fn save(self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        Stored::new(PIECE_NAMES_KEY, |_: &Self| true).write(store, &self)
    }

    /// Makes all lists of moves use this choice.
    pub fn apply(self, cx: &mut App) {
        cx.set_global(self);
    }

    /// The choice all lists of moves use.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// Writes one move given in standard algebraic notation.
    pub fn write(self, san: &str) -> String {
        if self == Self::Letters {
            return san.to_owned();
        }
        let figure = |letter| match letter {
            'K' => '♔',
            'Q' => '♕',
            'R' => '♖',
            'B' => '♗',
            'N' => '♘',
            other => other,
        };
        san.chars().map(figure).collect()
    }

    /// The row of the settings page.
    pub fn rows(self, language: Language) -> Vec<Row<Self>> {
        let choices = [
            (
                "letters",
                tr!(language, "settings.piece_names.letters"),
                Self::Letters,
            ),
            (
                "figures",
                tr!(language, "settings.piece_names.figures"),
                Self::Figures,
            ),
        ];
        vec![Row::new(
            "piece-names",
            tr!(language, "settings.piece_names"),
            tr!(language, "settings.piece_names.description"),
            Control::Choices(Vec::from(choices.map(|(id, label, names)| Choice {
                id,
                label,
                selected: self == names,
                change: names,
            }))),
        )]
    }
}

/// One move as the person wants to see it.
pub(crate) fn shown_move(san: &str, cx: &App) -> String {
    PieceNames::current(cx).write(san)
}

#[cfg(test)]
mod tests {
    use kingfisher_app::remember_choice::MemoryStore;

    use super::*;

    #[test]
    fn figures_replace_the_letters_of_pieces_only() {
        let figures = PieceNames::Figures;
        for (san, shown) in [
            ("Nbd7", "♘bd7"),
            ("Bxb4+", "♗xb4+"),
            ("Qh4#", "♕h4#"),
            ("Kf1", "♔f1"),
            ("Raxd1", "♖axd1"),
            ("bxa8=Q+", "bxa8=♕+"),
            ("O-O-O", "O-O-O"),
            ("e4", "e4"),
        ] {
            assert_eq!(figures.write(san), shown);
            assert_eq!(PieceNames::Letters.write(san), san);
        }
    }

    #[test]
    fn the_choice_survives_a_restart_and_a_broken_one_falls_back() {
        let store = MemoryStore::new();
        assert_eq!(PieceNames::load(&store), (PieceNames::Letters, false));
        PieceNames::Figures.save(&store).expect("saved");
        assert_eq!(store.read(PIECE_NAMES_KEY).as_deref(), Some("\"figures\""));
        assert_eq!(PieceNames::load(&store), (PieceNames::Figures, false));
        store.write(PIECE_NAMES_KEY, "\"runes\"").expect("written");
        assert_eq!(PieceNames::load(&store), (PieceNames::Letters, true));
    }

    #[gpui::test]
    fn all_lists_follow_the_applied_choice(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            assert_eq!(shown_move("Nf3", cx), "Nf3");
            PieceNames::Figures.apply(cx);
            assert_eq!(shown_move("Nf3", cx), "♘f3");
        });
    }

    #[test]
    fn the_row_marks_the_choice_in_use() {
        for names in [PieceNames::Letters, PieceNames::Figures] {
            let rows = names.rows(Language::English);
            let Control::Choices(choices) = &rows[0].control else {
                panic!("choices expected");
            };
            for choice in choices {
                assert_eq!(choice.selected, choice.change == names);
            }
        }
    }
}
