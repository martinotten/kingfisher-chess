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

/// Opens a pasted PGN or FEN.
///
/// A single-line six-field text with a rank separator is tried as a FEN
/// first; everything else is parsed losslessly as PGN and the first game is
/// returned.
///
/// # Errors
///
/// Returns [`OpenGameError::NoGame`] for empty text and
/// [`OpenGameError::InvalidFen`] for a FEN that shakmaty rejects.
pub fn open_pasted(text: &str) -> Result<PastedGame, OpenGameError> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(OpenGameError::NoGame);
    }
    if looks_like_fen(trimmed) {
        let start = StartPosition::from_fen(trimmed)
            .map_err(|_| OpenGameError::InvalidFen(trimmed.to_owned()))?;
        return Ok(PastedGame {
            tree: GameTree::new(start),
            notes: Vec::new(),
        });
    }
    let parsed = parse_pgn(trimmed)
        .into_iter()
        .next()
        .ok_or(OpenGameError::NoGame)?;
    Ok(PastedGame {
        tree: parsed.tree,
        notes: parsed.notes,
    })
}

fn looks_like_fen(trimmed: &str) -> bool {
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('[') {
        return false;
    }
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    fields.len() == 6 && fields.first().is_some_and(|board| board.contains('/'))
}
