//! Looking a player up in the rating list of FIDE, which Lichess publishes.

mod error;
mod parse_players;
mod port;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use url::form_urlencoded::Serializer;

pub use error::FideError;
pub use parse_players::FidePlayer;
pub use port::{FideHttp, FideRequest};

use crate::run_jobs::Cancel;
use parse_players::{keep_named, parse_players, words};

/// The search of Lichess in the rating list.
const SEARCH_URL: &str = "https://lichess.org/api/fide/player";

/// Most entries worth choosing from; a longer list says that the name is too common.
const MAX_FOUND: usize = 3;

/// What is known about a player at FIDE.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FideState {
    /// Nobody asked yet.
    #[default]
    NotAsked,
    /// The answer is awaited.
    Asking,
    /// The entries with this name, the likeliest first; empty when there is none.
    Found(Vec<FidePlayer>),
    /// The question was not answered.
    Failed(FideError),
}

impl FideState {
    /// The state an answer leads to.
    pub fn from_answer(answer: Result<Vec<FidePlayer>, FideError>) -> Self {
        answer.map_or_else(Self::Failed, Self::Found)
    }
}

/// Asks for the entries of a player.
pub struct FideList {
    source: Arc<dyn FideHttp>,
}

impl FideList {
    /// Creates the search backed by `source`.
    pub fn new(source: Arc<dyn FideHttp>) -> Self {
        Self { source }
    }

    /// Finds the entries whose name fits `name`, the likeliest first.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails or the answer is not understood.
    pub async fn find(&self, name: &str, cancel: &Cancel) -> Result<Vec<FidePlayer>, FideError> {
        let name = words(name);
        if name.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Serializer::new(String::new());
        query.append_pair("q", &name.join(" "));
        let request = FideRequest {
            url: format!("{SEARCH_URL}?{}", query.finish()),
        };
        let body = self.source.fetch(request, cancel.clone()).await?;
        let mut players = keep_named(parse_players(&body)?, &name);
        players.truncate(MAX_FOUND);
        Ok(players)
    }
}
