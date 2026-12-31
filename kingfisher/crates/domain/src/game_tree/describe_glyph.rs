//! Symbols and names of numeric annotation glyphs.

use super::Glyph;

const SYMBOLS: [(&str, u8); 36] = [
    ("!", 1),
    ("?", 2),
    ("!!", 3),
    ("??", 4),
    ("!?", 5),
    ("?!", 6),
    ("□", 7),
    ("⊗", 9),
    ("=", 10),
    ("∞", 13),
    ("⩲", 14),
    ("⩱", 15),
    ("±", 16),
    ("∓", 17),
    ("+-", 18),
    ("-+", 19),
    ("⨀", 22),
    ("↑↑", 32),
    ("↑", 36),
    ("→", 40),
    ("=∞", 44),
    ("⇆", 132),
    ("⊕", 138),
    ("∆", 140),
    ("N", 146),
    ("⨀", 23),
    ("↑↑", 33),
    ("↑", 37),
    ("→", 41),
    ("=∞", 45),
    ("⇆", 133),
    ("⊕", 139),
    ("+/-", 16),
    ("+/=", 14),
    ("=/+", 15),
    ("-/+", 17),
];

impl Glyph {
    /// The PGN symbol of this glyph, if it has one.
    pub fn symbol(self) -> Option<&'static str> {
        SYMBOLS
            .iter()
            .find(|(_, number)| *number == self.0)
            .map(|(symbol, _)| *symbol)
    }

    /// Parses a PGN glyph symbol, including textual aliases.
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        SYMBOLS
            .iter()
            .find(|(candidate, _)| *candidate == symbol)
            .map(|(_, number)| Self(*number))
    }
}
