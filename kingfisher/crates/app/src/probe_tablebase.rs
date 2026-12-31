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
pub use parse_position::{Outcome, TablebaseCategory, TablebaseData, TablebaseMove};
pub use port::{TablebaseHttp, TablebaseRequest};

use crate::allow_network::RequestError;
use crate::query_position::PositionQuery;
use crate::run_jobs::Cancel;

/// Largest number of pieces the tablebase covers.
const MAX_PIECES: usize = 7;

/// Base URL of the standard tablebase.
const TABLEBASE_BASE_URL: &str = "https://tablebase.lichess.org/standard";

/// Whether the tablebase covers the position: few pieces and nobody may castle any more.
pub fn is_covered(position: &Chess) -> bool {
    position.board().occupied().count() <= MAX_PIECES && !position.castles().any()
}

/// What the tablebase says about the position on the board.
pub type TablebaseState = PositionQuery<Chess, TablebaseData, TablebaseError>;

/// Builds the tablebase URL for a position.
fn tablebase_url(position: &Chess) -> String {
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

    /// Probes a position.
    ///
    /// # Errors
    ///
    /// Returns an error when the position is not covered, the request fails or the answer is not
    /// understood.
    pub async fn probe(
        &self,
        position: &Chess,
        cancel: &Cancel,
    ) -> Result<TablebaseData, TablebaseError> {
        if !is_covered(position) {
            return Err(TablebaseError::NotCovered);
        }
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
