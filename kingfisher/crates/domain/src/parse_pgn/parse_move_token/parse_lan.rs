//! Long algebraic notation parsing of a single move token.

use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Role};

pub(super) fn lan_to_move(pos: &Chess, word: &str) -> Option<Move> {
    let trimmed = word.trim_end_matches(['+', '#']);
    let (role, rest) = split_piece_prefix(trimmed);
    let compact = compact_lan(rest)?;
    let uci_text = normalize_promotion_case(&compact)?;
    let uci: UciMove = uci_text.parse().ok()?;
    let mv = uci.to_move(pos).ok()?;
    verify_role(role, mv).then_some(mv)
}

pub(super) fn compact_lan(rest: &str) -> Option<String> {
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

pub(super) fn split_piece_prefix(word: &str) -> (Option<Role>, &str) {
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

pub(super) fn looks_like_square(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('a'..='h'), Some('1'..='8'))
    )
}

pub(super) fn normalize_promotion_case(compact: &str) -> Option<String> {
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
