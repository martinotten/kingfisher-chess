//! Endgame tablebase probes for positions with at most seven pieces.

mod error;
mod parse;
mod port;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, FromSetup, Position};
use url::form_urlencoded::Serializer;

pub use error::TablebaseError;
pub use parse::{TablebaseCategory, TablebaseData, TablebaseMove};
pub use port::{TablebaseHttp, TablebaseRequest};

use crate::run_jobs::Cancel;

/// Largest number of pieces the tablebase covers.
pub const MAX_PIECES: usize = 7;

/// Base URL of the standard tablebase.
pub const TABLEBASE_BASE_URL: &str = "https://tablebase.lichess.org/standard";

/// Checks whether a FEN can be probed and returns its number of pieces.
pub fn inspect_position(fen: &str) -> Result<usize, TablebaseError> {
    let parsed = Fen::from_ascii(fen.as_bytes()).map_err(|_| TablebaseError::InvalidFen)?;
    let setup = parsed.into_setup();
    let castling = CastlingMode::detect(&setup);
    let chess = Chess::from_setup(setup, castling).map_err(|_| TablebaseError::InvalidFen)?;
    let pieces = chess.board().occupied().count();
    if pieces > MAX_PIECES {
        return Err(TablebaseError::NotProbeable { pieces });
    }
    Ok(pieces)
}

/// Builds the tablebase URL for a FEN.
pub fn tablebase_url(fen: &str) -> String {
    let mut serializer = Serializer::new(String::new());
    serializer.append_pair("fen", fen);
    format!("{TABLEBASE_BASE_URL}?{}", serializer.finish())
}

/// Tablebase probe flow.
pub struct Tablebase {
    source: Arc<dyn TablebaseHttp>,
}

impl Tablebase {
    /// Creates a tablebase flow backed by `source`.
    pub fn new(source: Arc<dyn TablebaseHttp>) -> Self {
        Self { source }
    }

    /// Probes a position when it is valid and has at most seven pieces.
    pub async fn probe(&self, fen: &str, cancel: &Cancel) -> Result<TablebaseData, TablebaseError> {
        inspect_position(fen)?;
        if cancel.is_cancelled() {
            return Err(TablebaseError::Cancelled);
        }
        let request = TablebaseRequest {
            url: tablebase_url(fen),
        };
        let body = self.source.fetch(request, cancel.clone()).await?;
        parse::parse_tablebase(&body)
    }
}
