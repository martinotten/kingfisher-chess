//! Standard algebraic notation and LAN fallbacks against legal moves.

use std::str::FromStr;

use shakmaty::san::{San, SanPlus};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, MoveList, Position, Role};

use super::parse_moves_text::is_null_token;
use crate::game_tree::Step;

/// Parses a move token into a [`Step`].
pub(crate) fn parse_step(pos: &Chess, word: &str) -> Option<Step> {
    if is_null_token(word) {
        return Some(Step::Null);
    }
    let legal = pos.legal_moves();
    parse_move_with_legal(pos, &legal, word).map(Step::Move)
}

#[cfg(test)]
pub(crate) fn parse_move(pos: &Chess, word: &str) -> Option<Move> {
    let legal = pos.legal_moves();
    parse_move_with_legal(pos, &legal, word)
}

/// Parses a move while reusing an already generated legal move list.
pub(crate) fn parse_move_with_legal(pos: &Chess, legal: &MoveList, word: &str) -> Option<Move> {
    if is_null_token(word) {
        return None;
    }
    match try_san(legal, word) {
        SanAttempt::Move(mv) => return Some(mv),
        SanAttempt::Illegal => return recover_illegal_san(legal, word),
        SanAttempt::NotSan => {}
    }
    if let Some(mv) = lan_to_move(pos, word) {
        return Some(mv);
    }
    let candidates = san_candidates(word);
    for candidate in candidates.iter().skip(1) {
        if let SanAttempt::Move(mv) = try_san(legal, candidate) {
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

enum SanAttempt {
    Move(Move),
    Illegal,
    NotSan,
}

fn try_san(legal: &MoveList, candidate: &str) -> SanAttempt {
    let Ok(san) = SanPlus::from_str(candidate) else {
        return SanAttempt::NotSan;
    };
    match match_san(legal, san.san) {
        Some(mv) => SanAttempt::Move(mv),
        None => SanAttempt::Illegal,
    }
}

fn recover_illegal_san(legal: &MoveList, word: &str) -> Option<Move> {
    let candidate = add_pawn_capture(word)?;
    match try_san(legal, &candidate) {
        SanAttempt::Move(mv) => Some(mv),
        SanAttempt::Illegal | SanAttempt::NotSan => None,
    }
}

struct NormalWant {
    role: Role,
    file: Option<shakmaty::File>,
    rank: Option<shakmaty::Rank>,
    capture: bool,
    to: shakmaty::Square,
    promotion: Option<Role>,
}

fn match_san(legal: &MoveList, san: San) -> Option<Move> {
    match san {
        San::Normal {
            role,
            file,
            rank,
            capture,
            to,
            promotion,
        } => {
            let want = NormalWant {
                role,
                file,
                rank,
                capture,
                to,
                promotion,
            };
            let mut matching = legal
                .iter()
                .copied()
                .filter(|candidate| normal_matches(*candidate, &want));
            match (matching.next(), matching.next()) {
                (Some(found), None) => Some(found),
                _ => None,
            }
        }
        San::Castle(side) => legal
            .iter()
            .copied()
            .find(|candidate| candidate.castling_side() == Some(side)),
        San::Put { role, to } => legal.iter().copied().find(|candidate| {
            matches!(
                *candidate,
                Move::Put {
                    role: candidate_role,
                    to: candidate_to
                } if candidate_role == role && candidate_to == to
            )
        }),
        San::Null => None,
    }
}

fn normal_matches(candidate: Move, want: &NormalWant) -> bool {
    match candidate {
        Move::Normal {
            role,
            from,
            capture,
            to,
            promotion,
        } => {
            role == want.role
                && to == want.to
                && want.file.is_none_or(|file| file == from.file())
                && want.rank.is_none_or(|rank| rank == from.rank())
                && want.capture == capture.is_some()
                && want.promotion == promotion
        }
        Move::EnPassant { from, to } => {
            want.role == Role::Pawn
                && to == want.to
                && want.file.is_none_or(|file| file == from.file())
                && want.rank.is_none_or(|rank| rank == from.rank())
                && want.capture
                && want.promotion.is_none()
        }
        _ => false,
    }
}

#[cfg(test)]
pub(crate) fn san_to_move(pos: &Chess, candidate: &str) -> Option<Move> {
    let Ok(san) = SanPlus::from_str(candidate) else {
        return None;
    };
    match_san(&pos.legal_moves(), san.san)
}

pub(crate) fn san_candidates(word: &str) -> Vec<String> {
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

pub(crate) fn add_pawn_capture(word: &str) -> Option<String> {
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

pub(crate) fn lan_to_move(pos: &Chess, word: &str) -> Option<Move> {
    let trimmed = word.trim_end_matches(['+', '#']);
    let (role, rest) = split_piece_prefix(trimmed);
    let compact = compact_lan(rest)?;
    let uci_text = normalize_promotion_case(&compact)?;
    let uci: UciMove = uci_text.parse().ok()?;
    let mv = uci.to_move(pos).ok()?;
    verify_role(role, mv).then_some(mv)
}

pub(crate) fn compact_lan(rest: &str) -> Option<String> {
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

pub(crate) fn split_piece_prefix(word: &str) -> (Option<Role>, &str) {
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

pub(crate) fn looks_like_square(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('a'..='h'), Some('1'..='8'))
    )
}

pub(crate) fn normalize_promotion_case(compact: &str) -> Option<String> {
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
