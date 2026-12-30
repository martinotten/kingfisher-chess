//! Endgame tablebase probes for positions with at most seven pieces.

mod error;
mod parse_position;
mod port;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use shakmaty::fen::Fen;
use shakmaty::{Chess, EnPassantMode, Position};
use url::form_urlencoded::Serializer;

pub use error::TablebaseError;
pub use parse_position::{TablebaseCategory, TablebaseData, TablebaseMove};
pub use port::{TablebaseHttp, TablebaseRequest};

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

/// Largest number of pieces the tablebase covers.
pub const MAX_PIECES: usize = 7;

/// Base URL of the standard tablebase.
pub const TABLEBASE_BASE_URL: &str = "https://tablebase.lichess.org/standard";

/// Checks whether a position can be probed and returns its number of pieces.
pub fn inspect_position(position: &Chess) -> Result<usize, TablebaseError> {
    let pieces = position.board().occupied().count();
    if pieces > MAX_PIECES {
        return Err(TablebaseError::NotProbeable { pieces });
    }
    Ok(pieces)
}

/// Builds the tablebase URL for a position.
pub fn tablebase_url(position: &Chess) -> String {
    let fen = Fen::from_position(position, EnPassantMode::Legal).to_string();
    let mut serializer = Serializer::new(String::new());
    serializer.append_pair("fen", &fen);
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

    /// Probes a position when it has at most seven pieces.
    pub async fn probe(
        &self,
        position: &Chess,
        cancel: &Cancel,
    ) -> Result<TablebaseData, TablebaseError> {
        inspect_position(position)?;
        if cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        let request = TablebaseRequest {
            url: tablebase_url(position),
        };
        let body = self.source.fetch(request, cancel.clone()).await?;
        parse_position::parse_tablebase(&body, position)
    }
}
