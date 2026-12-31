//! Opening a game from text: PGN, a position as FEN, or the link to a game on
//! Lichess or Chess.com.
//!
//! [`read_pasted`] tells what a text is. A link names a game that a
//! [`GameFetcher`] asks the server for; nothing else leaves the computer.

mod convert_moves;
mod error;
mod fetch_game;
mod parse_link;
mod port;
#[cfg(test)]
mod tests;

pub use error::PasteError;
pub use fetch_game::GameFetcher;
use kingfisher_domain::game_tree::{GameTree, StartPosition};
use kingfisher_domain::parse_pgn::parse_pgn;
pub use parse_link::GameLink;
pub use port::{LinkHttp, LinkRequest};

/// What a pasted text turned out to be.
#[derive(Clone, Debug)]
pub enum Pasted {
    /// At least one game, in the order of the text.
    Games(Vec<GameTree>),
    /// The address of a game that a server knows.
    Link(GameLink),
}

/// Tells what `text` is.
///
/// A FEN may lack its last fields and becomes a game without moves.
///
/// # Errors
///
/// Returns why nothing can be opened.
pub fn read_pasted(text: &str) -> Result<Pasted, PasteError> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if let Some(link) = GameLink::read(text) {
        return link.map(Pasted::Link);
    }
    if looks_like_fen(text) {
        let start =
            StartPosition::from_fen(&complete_fen(text)).map_err(|_| PasteError::InvalidFen)?;
        return Ok(Pasted::Games(vec![GameTree::new(start)]));
    }
    let games = read_games(text);
    if games.is_empty() {
        return Err(PasteError::NoGame);
    }
    Ok(Pasted::Games(games))
}

/// The games in `text`; text without a tag or a move is none.
fn read_games(text: &str) -> Vec<GameTree> {
    let games = parse_pgn(text).into_iter().map(|parsed| parsed.tree);
    games
        .filter(|tree| !tree.tags().is_empty() || tree.main_line().nth(1).is_some())
        .collect()
}

/// Adds the fields that are missing at the end, so that files hold a full FEN.
fn complete_fen(text: &str) -> String {
    let given: Vec<&str> = text.split_whitespace().collect();
    let missing = ["", "w", "-", "-", "0", "1"].into_iter().skip(given.len());
    given
        .iter()
        .copied()
        .chain(missing)
        .collect::<Vec<_>>()
        .join(" ")
}

fn looks_like_fen(text: &str) -> bool {
    if text.contains(['\n', '\r', '[']) {
        return false;
    }
    let mut fields = text.split_whitespace();
    let board = fields.next().unwrap_or_default();
    board.matches('/').count() == 7 && fields.count() <= 5
}
