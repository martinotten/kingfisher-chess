//! Case and accent folding shared by filters and their SQL expressions.

/// Accented lower-case letters folded by [`normalize_search_text`].
pub const LATIN_ACCENTED: &str =
    "àáâãäåāăąçćčďđèéêëēėęěğìíîïĩīįıłñńňòóôõöøōőœřśšşťţùúûüũūůűýÿžźżæß";
/// Plain lower-case letters matching [`LATIN_ACCENTED`] character by character.
pub const LATIN_PLAIN: &str = "aaaaaaaaacccddeeeeeeeeegiiiiiiiilnnnooooooorrsssttuuuuuuuuyyzzzas";

/// Folds case and common Latin accents for substring matching.
pub fn normalize_search_text(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(fold_accent)
        .collect()
}

/// Splits a search into normalized whitespace-separated terms.
pub fn search_terms(text: &str) -> Vec<String> {
    normalize_search_text(text)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn fold_accent(ch: char) -> char {
    let mut accented = LATIN_ACCENTED.chars();
    let mut plain = LATIN_PLAIN.chars();
    while let (Some(from), Some(to)) = (accented.next(), plain.next()) {
        if from == ch {
            return to;
        }
    }
    ch
}
