//! Case and accent folding shared by filters and their SQL expressions.

use super::apply_folding::{fold_lower_char, text_fold_mode};

/// Accented lower-case letters from the original ASCII folding table.
pub const LATIN_ACCENTED: &str =
    "àáâãäåāăąçćčďđèéêëēėęěğìíîïĩīįıłñńňòóôõöøōőœřśšşťţùúûüũūůűýÿžźżæß";
/// Plain lower-case letters matching [`LATIN_ACCENTED`].
pub const LATIN_PLAIN: &str = "aaaaaaaaacccddeeeeeeeeegiiiiiiiilnnnooooooorrsssttuuuuuuuuyyzzzas";

/// Which SQL folding expression matches the stored searchable text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum FoldMode {
    /// Every relevant character is ASCII, so only lower-casing is needed.
    #[default]
    Ascii,
    /// Only Latin accents that decompose are present.
    Strip,
    /// Special Latin letters or non-Latin scripts require the full fold.
    Full,
}

/// Folds case and accents for substring matching.
pub fn normalize_search_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        for lower in ch.to_lowercase() {
            if let Some(folded) = fold_lower_char(lower) {
                out.push_str(folded);
            } else {
                out.push(lower);
            }
        }
    }
    out
}

/// Splits a search into normalized whitespace-separated terms.
pub fn search_terms(text: &str) -> Vec<String> {
    normalize_search_text(text)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Classifies which SQL folding mode is sufficient for `text`.
pub fn fold_mode_for_text(text: &str) -> FoldMode {
    text_fold_mode(text)
}
