//! Splits a UCI line into its first word and parses `bestmove`.

use kingfisher_app::run_engine::{BestMove, SearchEnd};
use shakmaty::{Chess, Move, Position, uci::UciMove};

/// Splits text into its first word and the rest without leading whitespace.
pub(super) fn split_word(text: &str) -> (&str, &str) {
    let trimmed = text.trim_start();
    match trimmed.find(char::is_whitespace) {
        Some(index) => {
            let word = trimmed.get(..index).unwrap_or(trimmed);
            let rest = trimmed.get(index..).unwrap_or("").trim_start();
            (word, rest)
        }
        None => (trimmed, ""),
    }
}

/// Parses the part after `bestmove` relative to the searched position.
pub(super) fn parse_bestmove(rest: &str, position: &Chess) -> SearchEnd {
    let mut tokens = rest.split_ascii_whitespace();
    let best_move = parse_best_move(tokens.next(), position);
    let ponder = match &best_move {
        BestMove::Move(best) => parse_ponder(&mut tokens, position, *best),
        BestMove::None | BestMove::Illegal { .. } => None,
    };
    SearchEnd { best_move, ponder }
}

fn parse_best_move(token: Option<&str>, position: &Chess) -> BestMove {
    let Some(token) = token else {
        return BestMove::Illegal {
            text: String::new(),
        };
    };
    if matches!(token, "0000" | "(none)" | "none") {
        return BestMove::None;
    }
    match parse_uci_move(token, position) {
        Some(mv) => BestMove::Move(mv),
        None => BestMove::Illegal {
            text: token.to_string(),
        },
    }
}

fn parse_ponder<'a>(
    tokens: &mut impl Iterator<Item = &'a str>,
    position: &Chess,
    best: Move,
) -> Option<Move> {
    if tokens.next() != Some("ponder") {
        return None;
    }
    let mut after = position.clone();
    after.play_unchecked(best);
    parse_move_token(tokens.next(), &after)
}

/// Parses one UCI move token; `0000` and illegal moves yield none.
pub(super) fn parse_move_token(token: Option<&str>, position: &Chess) -> Option<Move> {
    let token = token?;
    if matches!(token, "0000" | "(none)" | "none") {
        return None;
    }
    parse_uci_move(token, position)
}

fn parse_uci_move(token: &str, position: &Chess) -> Option<Move> {
    let uci = UciMove::from_ascii(token.as_bytes()).ok()?;
    uci.to_move(position).ok()
}
