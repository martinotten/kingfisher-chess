//! One canonical position key for repetition and transposition rules.

use std::fmt;

use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::{Chess, EnPassantMode};

/// A position identity ignoring move clocks and keeping castling and en passant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PositionKey(String);

impl PositionKey {
    /// Canonical key of a position for repetition and transposition checks.
    pub fn of(position: &Chess) -> Self {
        let fen = Fen::from_position(position, EnPassantMode::Legal).to_string();
        let key = fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
        Self(key)
    }

    /// Builds a key from its canonical text, as stored in progress files.
    pub fn from_text(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The canonical text of the key.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PositionKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{CastlingMode, FromSetup, Position};

    #[test]
    fn clocks_do_not_change_the_key_but_position_fields_do() {
        let base = Chess::default();
        let mut setup = base.to_setup(EnPassantMode::Always);
        let key = PositionKey::of(&base);
        setup.halfmoves = 9;
        setup.fullmoves = 42u32.try_into().unwrap();
        let later = Chess::from_setup(setup, CastlingMode::Standard).unwrap();
        assert_eq!(PositionKey::of(&later), key);
        assert_eq!(key.as_str(), format!("{key}"));
        let mut changed = base.to_setup(EnPassantMode::Always);
        changed.turn = shakmaty::Color::Black;
        let black = Chess::from_setup(changed, CastlingMode::Standard).unwrap();
        assert_ne!(PositionKey::of(&black), key);
    }
}
