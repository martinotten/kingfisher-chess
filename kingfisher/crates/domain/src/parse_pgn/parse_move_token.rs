use std::str::FromStr;

use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Role};

use crate::game_tree::{Glyph, Step};

/// Removes a leading move number such as `12.` or `3...`; returns the rest.
pub(super) fn strip_move_number(word: &str) -> &str {
    let digits_end = word
        .char_indices()
        .find(|(_, ch)| !ch.is_ascii_digit())
        .map_or(word.len(), |(index, _)| index);
    if digits_end == 0 {
        return strip_leading_dots(word);
    }
    let after_digits = word.get(digits_end..).unwrap_or("");
    if after_digits.starts_with(['.', '…']) {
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

/// Splits annotation glyphs glued to the end of a move token.
pub(super) fn strip_glyphs(mut word: &str) -> (&str, Vec<Glyph>) {
    let mut found = Vec::new();
    while let Some((rest, glyph)) = cut_one_glyph(word) {
        found.push(glyph);
        word = rest;
    }
    found.reverse();
    (word, found)
}

fn cut_one_glyph(word: &str) -> Option<(&str, Glyph)> {
    for (suffix, number) in [
        ("!!", 3),
        ("??", 4),
        ("!?", 5),
        ("?!", 6),
        ("!", 1),
        ("?", 2),
    ] {
        if let Some(rest) = word.strip_suffix(suffix) {
            return Some((rest, Glyph(number)));
        }
    }
    None
}

/// Parses a standalone glyph token such as `!`, `?!` or `±`.
pub(super) fn parse_glyph(word: &str) -> Option<Glyph> {
    let number = match word {
        "!" => 1,
        "?" => 2,
        "!!" => 3,
        "??" => 4,
        "!?" => 5,
        "?!" => 6,
        "□" => 7,
        "⊗" => 9,
        "=" => 10,
        "∞" => 13,
        "⩲" => 14,
        "⩱" => 15,
        "±" => 16,
        "∓" => 17,
        "+-" => 18,
        "-+" => 19,
        "⨀" => 22,
        "↑↑" => 32,
        "↑" => 36,
        "→" => 40,
        "=∞" => 44,
        "⇆" => 132,
        "⊕" => 138,
        "∆" => 140,
        "N" => 146,
        "+/-" => 16,
        "+/=" => 14,
        "=/+" => 15,
        "-/+" => 17,
        _ => return None,
    };
    Some(Glyph(number))
}

/// Parses a PGN numeric glyph token beginning with `$`.
pub(super) fn parse_dollar_glyph(word: &str) -> Option<Glyph> {
    word.strip_prefix('$')?.parse::<u8>().ok().map(Glyph)
}

pub(super) fn is_ep_marker(word: &str) -> bool {
    matches!(word, "e.p." | "ep" | "e.p")
}

fn is_null_token(word: &str) -> bool {
    let lowered = word.to_ascii_lowercase();
    matches!(word, "--" | "Z0" | "z0") || matches!(lowered.as_str(), "null" | "pass")
}

/// Parses a move token into a [`Step`].
pub(super) fn parse_step(pos: &Chess, word: &str) -> Option<Step> {
    if is_null_token(word) {
        return Some(Step::Null);
    }
    parse_move(pos, word).map(Step::Move)
}

enum SanAttempt {
    Move(Move),
    Illegal,
    NotSan,
}

fn parse_move(pos: &Chess, word: &str) -> Option<Move> {
    match try_san(pos, word) {
        SanAttempt::Move(mv) => return Some(mv),
        SanAttempt::Illegal => return recover_illegal_san(pos, word),
        SanAttempt::NotSan => {}
    }
    if let Some(mv) = lan_to_move(pos, word) {
        return Some(mv);
    }
    let candidates = san_candidates(word);
    for candidate in candidates.iter().skip(1) {
        if let SanAttempt::Move(mv) = try_san(pos, candidate) {
            return Some(mv);
        }
    }
    for candidate in candidates.iter().skip(1) {
        if let Some(mv) = lan_to_move(pos, candidate) {
            return Some(mv);
        }
    }
    None
}

fn recover_illegal_san(pos: &Chess, word: &str) -> Option<Move> {
    let candidate = add_pawn_capture(word)?;
    match try_san(pos, &candidate) {
        SanAttempt::Move(mv) => Some(mv),
        SanAttempt::Illegal | SanAttempt::NotSan => None,
    }
}

/// Whether a token has the shape of a move, so an illegal one ends the line
/// instead of being kept as an annotation word.
pub(super) fn looks_like_move(word: &str) -> bool {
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

fn san_candidates(word: &str) -> Vec<String> {
    let mut candidates = vec![word.to_string()];
    let zeroes = word.replace('0', "O");
    if zeroes != word {
        candidates.push(zeroes);
    }
    let promoted = with_promotion_equals(word);
    if promoted != word {
        let zero_promoted = promoted.replace('0', "O");
        if zero_promoted != promoted {
            candidates.push(zero_promoted);
        }
        candidates.push(promoted);
    }
    if let Some(added) = add_pawn_capture(word) {
        candidates.push(added);
    }
    candidates
}

fn with_promotion_equals(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let mut out = String::new();
    for (index, ch) in chars.iter().enumerate() {
        if matches!(ch, 'Q' | 'R' | 'B' | 'N') {
            let previous = index.checked_sub(1).and_then(|i| chars.get(i)).copied();
            if matches!(previous, Some('1' | '8')) {
                out.push('=');
            }
        }
        out.push(*ch);
    }
    out
}

fn add_pawn_capture(word: &str) -> Option<String> {
    let [first, second, rank, ..] = word.as_bytes() else {
        return None;
    };
    if !(b'a'..=b'h').contains(first) || !(b'a'..=b'h').contains(second) {
        return None;
    }
    if first == second || !(b'1'..=b'8').contains(rank) {
        return None;
    }
    Some(format!(
        "{}x{}",
        *first as char,
        word.get(1..).unwrap_or("")
    ))
}

fn try_san(pos: &Chess, candidate: &str) -> SanAttempt {
    let Ok(san) = SanPlus::from_str(candidate) else {
        return SanAttempt::NotSan;
    };
    match san.san.to_move(pos) {
        Ok(mv) => SanAttempt::Move(mv),
        Err(_) => SanAttempt::Illegal,
    }
}

#[cfg(test)]
fn san_to_move(pos: &Chess, candidate: &str) -> Option<Move> {
    match try_san(pos, candidate) {
        SanAttempt::Move(mv) => Some(mv),
        SanAttempt::Illegal | SanAttempt::NotSan => None,
    }
}

fn lan_to_move(pos: &Chess, word: &str) -> Option<Move> {
    let trimmed = word.trim_end_matches(['+', '#']);
    let (role, rest) = split_piece_prefix(trimmed);
    let compact = compact_lan(rest)?;
    let uci_text = normalize_promotion_case(&compact)?;
    let uci: UciMove = uci_text.parse().ok()?;
    let mv = uci.to_move(pos).ok()?;
    verify_role(role, mv).then_some(mv)
}

fn compact_lan(rest: &str) -> Option<String> {
    let bytes = rest.as_bytes();
    if (bytes.len() == 5 || bytes.len() == 6) && matches!(bytes.get(2), Some(b'-' | b'x')) {
        let from = rest.get(..2)?;
        let to = rest.get(3..)?;
        return Some(format!("{from}{to}"));
    }
    if (4..=6).contains(&bytes.len()) {
        return Some(rest.to_string());
    }
    None
}

fn split_piece_prefix(word: &str) -> (Option<Role>, &str) {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return (None, word);
    };
    if matches!(first, 'K' | 'Q' | 'R' | 'B' | 'N') {
        let rest = word.get(first.len_utf8()..).unwrap_or("");
        if looks_like_square(rest) {
            return (
                Some(match first {
                    'K' => Role::King,
                    'Q' => Role::Queen,
                    'R' => Role::Rook,
                    'B' => Role::Bishop,
                    _ => Role::Knight,
                }),
                rest,
            );
        }
    }
    (None, word)
}

fn looks_like_square(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('a'..='h'), Some('1'..='8'))
    )
}

fn normalize_promotion_case(compact: &str) -> Option<String> {
    let mut chars: Vec<char> = compact.chars().collect();
    if let Some(last) = chars.get_mut(4) {
        if !matches!(*last, 'q' | 'r' | 'b' | 'n' | 'Q' | 'R' | 'B' | 'N') {
            return None;
        }
        *last = last.to_ascii_lowercase();
    }
    if chars.len() != 4 && chars.len() != 5 {
        return None;
    }
    Some(chars.into_iter().collect())
}

fn verify_role(role: Option<Role>, mv: Move) -> bool {
    match role {
        Some(expected) => mv.role() == expected,
        None => true,
    }
}

#[cfg(test)]
mod tests;
