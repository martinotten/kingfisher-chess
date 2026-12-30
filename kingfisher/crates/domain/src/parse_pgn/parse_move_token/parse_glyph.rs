//! Annotation glyphs attached to words and standalone glyph tokens.

use crate::game_tree::Glyph;

/// Splits annotation glyphs glued to the end of a move token.
pub(crate) fn strip_glyphs(mut word: &str) -> (&str, Vec<Glyph>) {
    if !may_end_in_glyph(word) {
        return (word, Vec::new());
    }
    let mut found = Vec::new();
    while let Some((rest, glyph)) = cut_one_glyph(word) {
        found.push(glyph);
        word = rest;
    }
    found.reverse();
    (word, found)
}

fn may_end_in_glyph(word: &str) -> bool {
    match word.as_bytes().last() {
        None => false,
        Some(byte) if *byte >= 0x80 => true,
        Some(b'!' | b'?' | b'=' | b'-' | b'+' | b'/' | b'N') => true,
        Some(_) => false,
    }
}

fn cut_one_glyph(word: &str) -> Option<(&str, Glyph)> {
    for length in [2usize, 1] {
        let Some(start) = word.len().checked_sub(length) else {
            continue;
        };
        let Some(suffix) = word.get(start..) else {
            continue;
        };
        let Some(glyph) = Glyph::from_symbol(suffix) else {
            continue;
        };
        if matches!(glyph.0, 1..=6) {
            return Some((word.get(..start)?, glyph));
        }
    }
    None
}

/// Parses a standalone glyph token such as `!`, `?!` or `±`.
pub(crate) fn parse_glyph(word: &str) -> Option<Glyph> {
    Glyph::from_symbol(word)
}

/// Parses a PGN numeric glyph token beginning with `$`.
pub(crate) fn parse_dollar_glyph(word: &str) -> Option<Glyph> {
    word.strip_prefix('$')?.parse::<u8>().ok().map(Glyph)
}
