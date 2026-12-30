//! Move numbers, null-move words and other word-level token rules.

/// Removes a leading move number such as `12.` or `3...`; returns the rest.
pub(crate) fn strip_move_number(word: &str) -> &str {
    let bytes = word.as_bytes();
    let mut digits_end = 0_usize;
    while matches!(bytes.get(digits_end), Some(b'0'..=b'9')) {
        digits_end += 1;
    }
    if digits_end == 0 {
        return strip_leading_dots(word);
    }
    let after_digits = word.get(digits_end..).unwrap_or("");
    if after_digits.starts_with('.') {
        after_digits.trim_start_matches('.')
    } else if after_digits.starts_with('…') {
        after_digits.trim_start_matches(['.', '…'])
    } else {
        word
    }
}

fn strip_leading_dots(word: &str) -> &str {
    if word.starts_with(['.', '…']) {
        word.trim_start_matches(['.', '…'])
    } else {
        word
    }
}

pub(crate) fn is_ep_marker(word: &str) -> bool {
    matches!(word, "e.p." | "ep" | "e.p")
}

pub(crate) fn is_null_token(word: &str) -> bool {
    matches!(word, "--" | "Z0" | "z0")
        || word.eq_ignore_ascii_case("null")
        || word.eq_ignore_ascii_case("pass")
}

/// Whether a token has the shape of a move, so an illegal one ends the line
/// instead of being kept as an annotation word.
pub(crate) fn looks_like_move(word: &str) -> bool {
    let word = word.trim();
    if word.is_empty() {
        return false;
    }
    if matches!(word, "O-O" | "O-O-O" | "0-0" | "0-0-0")
        || word.starts_with("O-O")
        || word.starts_with("0-0")
    {
        return true;
    }
    let has_digit = word.chars().any(|ch| ch.is_ascii_digit());
    if word.contains('=') && has_digit {
        return true;
    }
    has_digit
        && word
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic())
}
