//! Opening pasted PGN text or a pasted FEN.

use kingfisher_domain::game_tree::{GameTree, StartPosition};
use kingfisher_domain::parse_pgn::{ParseNote, parse_pgn};

use super::error::OpenGameError;

/// A game built from pasted text.
#[derive(Clone, Debug)]
pub struct PastedGame {
    /// The parsed tree.
    pub tree: GameTree,
    /// Unread places reported by the PGN parser.
    pub notes: Vec<ParseNote>,
}

/// Opens every pasted game, or a pasted FEN as one empty game.
///
/// A FEN with one to six fields is accepted; shakmaty fills the missing
/// fields with defaults. Everything else is parsed losslessly as PGN and all
/// games are returned in source order.
///
/// # Errors
///
/// Returns [`OpenGameError::NoGame`] for empty text and
/// [`OpenGameError::InvalidFen`] for a FEN that shakmaty rejects.
pub fn open_pasted(text: &str) -> Result<Vec<PastedGame>, OpenGameError> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(OpenGameError::NoGame);
    }
    if looks_like_fen(trimmed) {
        let start = StartPosition::from_fen(trimmed)
            .map_err(|_| OpenGameError::InvalidFen(trimmed.to_owned()))?;
        return Ok(vec![PastedGame {
            tree: GameTree::new(start),
            notes: Vec::new(),
        }]);
    }
    let games: Vec<PastedGame> = parse_pgn(trimmed)
        .into_iter()
        .map(|parsed| PastedGame {
            tree: parsed.tree,
            notes: parsed.notes,
        })
        .collect();
    if games.is_empty() {
        return Err(OpenGameError::NoGame);
    }
    Ok(games)
}

fn looks_like_fen(trimmed: &str) -> bool {
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('[') {
        return false;
    }
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    (1..=6).contains(&fields.len()) && fields.first().is_some_and(|board| board.contains('/'))
}
