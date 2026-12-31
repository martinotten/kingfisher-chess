//! Static Latin folding table shared by search text matching.
//!
//! The table mirrors the SQL full-fold expression: lower-case, strip accents
//! where they decompose, and replace letters without a decomposition.

use super::filter_text::FoldMode;

/// Special letters that need an explicit replacement after accent stripping.
pub const SPECIAL_REPLACEMENTS: &[(&str, &str)] = &[
    ("ø", "o"),
    ("ł", "l"),
    ("đ", "d"),
    ("ð", "d"),
    ("æ", "ae"),
    ("œ", "oe"),
    ("ß", "ss"),
    ("ı", "i"),
    ("þ", "th"),
    ("ŋ", "n"),
    ("ħ", "h"),
    ("ŧ", "t"),
    ("ĸ", "k"),
    ("ŀ", "l"),
    ("ĳ", "ij"),
];

const LATIN_FOLD: &[(char, &str)] = &[
    ('\u{DF}', "ss"),
    ('\u{E0}', "a"),
    ('\u{E1}', "a"),
    ('\u{E2}', "a"),
    ('\u{E3}', "a"),
    ('\u{E4}', "a"),
    ('\u{E5}', "a"),
    ('\u{E6}', "ae"),
    ('\u{E7}', "c"),
    ('\u{E8}', "e"),
    ('\u{E9}', "e"),
    ('\u{EA}', "e"),
    ('\u{EB}', "e"),
    ('\u{EC}', "i"),
    ('\u{ED}', "i"),
    ('\u{EE}', "i"),
    ('\u{EF}', "i"),
    ('\u{F0}', "d"),
    ('\u{F1}', "n"),
    ('\u{F2}', "o"),
    ('\u{F3}', "o"),
    ('\u{F4}', "o"),
    ('\u{F5}', "o"),
    ('\u{F6}', "o"),
    ('\u{F8}', "o"),
    ('\u{F9}', "u"),
    ('\u{FA}', "u"),
    ('\u{FB}', "u"),
    ('\u{FC}', "u"),
    ('\u{FD}', "y"),
    ('\u{FE}', "th"),
    ('\u{FF}', "y"),
    ('\u{101}', "a"),
    ('\u{103}', "a"),
    ('\u{105}', "a"),
    ('\u{107}', "c"),
    ('\u{109}', "c"),
    ('\u{10B}', "c"),
    ('\u{10D}', "c"),
    ('\u{10F}', "d"),
    ('\u{111}', "d"),
    ('\u{113}', "e"),
    ('\u{115}', "e"),
    ('\u{117}', "e"),
    ('\u{119}', "e"),
    ('\u{11B}', "e"),
    ('\u{11D}', "g"),
    ('\u{11F}', "g"),
    ('\u{121}', "g"),
    ('\u{123}', "g"),
    ('\u{125}', "h"),
    ('\u{127}', "h"),
    ('\u{129}', "i"),
    ('\u{12B}', "i"),
    ('\u{12D}', "i"),
    ('\u{12F}', "i"),
    ('\u{131}', "i"),
    ('\u{133}', "ij"),
    ('\u{135}', "j"),
    ('\u{137}', "k"),
    ('\u{138}', "k"),
    ('\u{13A}', "l"),
    ('\u{13C}', "l"),
    ('\u{13E}', "l"),
    ('\u{140}', "l"),
    ('\u{142}', "l"),
    ('\u{144}', "n"),
    ('\u{146}', "n"),
    ('\u{148}', "n"),
    ('\u{14B}', "n"),
    ('\u{14D}', "o"),
    ('\u{14F}', "o"),
    ('\u{151}', "o"),
    ('\u{153}', "oe"),
    ('\u{155}', "r"),
    ('\u{157}', "r"),
    ('\u{159}', "r"),
    ('\u{15B}', "s"),
    ('\u{15D}', "s"),
    ('\u{15F}', "s"),
    ('\u{161}', "s"),
    ('\u{163}', "t"),
    ('\u{165}', "t"),
    ('\u{167}', "t"),
    ('\u{169}', "u"),
    ('\u{16B}', "u"),
    ('\u{16D}', "u"),
    ('\u{16F}', "u"),
    ('\u{171}', "u"),
    ('\u{173}', "u"),
    ('\u{175}', "w"),
    ('\u{177}', "y"),
    ('\u{17A}', "z"),
    ('\u{17C}', "z"),
    ('\u{17E}', "z"),
    ('\u{1A1}', "o"),
    ('\u{1B0}', "u"),
    ('\u{1CE}', "a"),
    ('\u{1D0}', "i"),
    ('\u{1D2}', "o"),
    ('\u{1D4}', "u"),
    ('\u{1D6}', "u"),
    ('\u{1D8}', "u"),
    ('\u{1DA}', "u"),
    ('\u{1DC}', "u"),
    ('\u{1DF}', "a"),
    ('\u{1E1}', "a"),
    ('\u{1E3}', "ae"),
    ('\u{1E7}', "g"),
    ('\u{1E9}', "k"),
    ('\u{1EB}', "o"),
    ('\u{1ED}', "o"),
    ('\u{1EF}', "\u{292}"),
    ('\u{1F0}', "j"),
    ('\u{1F5}', "g"),
    ('\u{1F9}', "n"),
    ('\u{1FB}', "a"),
    ('\u{1FD}', "ae"),
    ('\u{1FF}', "o"),
    ('\u{201}', "a"),
    ('\u{203}', "a"),
    ('\u{205}', "e"),
    ('\u{207}', "e"),
    ('\u{209}', "i"),
    ('\u{20B}', "i"),
    ('\u{20D}', "o"),
    ('\u{20F}', "o"),
    ('\u{211}', "r"),
    ('\u{213}', "r"),
    ('\u{215}', "u"),
    ('\u{217}', "u"),
    ('\u{219}', "s"),
    ('\u{21B}', "t"),
    ('\u{21F}', "h"),
    ('\u{227}', "a"),
    ('\u{229}', "e"),
    ('\u{22B}', "o"),
    ('\u{22D}', "o"),
    ('\u{22F}', "o"),
    ('\u{231}', "o"),
    ('\u{233}', "y"),
];

const UNSAFE_STRIP_RANGES: &[(u32, u32)] = &[
    (0x00C6, 0x00C6),
    (0x00D0, 0x00D0),
    (0x00D8, 0x00D8),
    (0x00DE, 0x00DF),
    (0x00E6, 0x00E6),
    (0x00F0, 0x00F0),
    (0x00F8, 0x00F8),
    (0x00FE, 0x00FE),
    (0x0110, 0x0111),
    (0x0126, 0x0127),
    (0x0131, 0x0133),
    (0x0138, 0x0138),
    (0x013F, 0x0142),
    (0x014A, 0x014B),
    (0x0152, 0x0153),
    (0x0166, 0x0167),
    (0x01E2, 0x01E3),
    (0x01FC, 0x01FF),
    (0x0374, 0x0374),
    (0x037E, 0x037E),
    (0x0385, 0x038A),
    (0x038C, 0x038C),
    (0x038E, 0x0390),
    (0x03AA, 0x03B0),
    (0x03CA, 0x03CE),
    (0x03D3, 0x03D4),
    (0x0400, 0x0401),
    (0x0403, 0x0403),
    (0x0407, 0x0407),
    (0x040C, 0x040E),
    (0x0419, 0x0419),
    (0x0439, 0x0439),
    (0x0450, 0x0451),
    (0x0453, 0x0453),
    (0x0457, 0x0457),
    (0x045C, 0x045E),
    (0x0476, 0x0477),
    (0x0483, 0x0489),
    (0x04C1, 0x04C2),
    (0x04D0, 0x04D3),
    (0x04D6, 0x04D7),
    (0x04DA, 0x04DF),
    (0x04E2, 0x04E7),
    (0x04EA, 0x04F5),
    (0x04F8, 0x04F9),
];

/// Folds one already lower-case core character, or keeps it unchanged.
pub(super) fn fold_lower_char(ch: char) -> Option<&'static str> {
    if ('\u{0300}'..='\u{036F}').contains(&ch) {
        return Some("");
    }
    LATIN_FOLD
        .binary_search_by_key(&ch, |(key, _)| *key)
        .ok()
        .and_then(|index| LATIN_FOLD.get(index))
        .map(|(_, replacement)| *replacement)
}

/// Whether the full folding expression is needed for one character.
pub(super) fn needs_full_fold(ch: char) -> bool {
    if ch.is_ascii() {
        return false;
    }
    let code = ch as u32;
    if code > 0x052F {
        return true;
    }
    UNSAFE_STRIP_RANGES
        .iter()
        .any(|(start, end)| (*start..=*end).contains(&code))
}

/// Classifies the text's fold needs using the same characters as the table.
pub(super) fn text_fold_mode(text: &str) -> FoldMode {
    let mut mode = FoldMode::Ascii;
    for ch in text.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii() {
            continue;
        }
        if needs_full_fold(ch) {
            return FoldMode::Full;
        }
        mode = FoldMode::Strip;
    }
    mode
}
