//! Asking Lichess what was played in a position: master games and games of its own players.

mod build_urls;
mod error;
mod filter_online;
mod parse_position;
mod port;
mod remember_source;
mod store_cache;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kingfisher_domain::game_tree::GameTree;
use kingfisher_domain::parse_pgn::parse_game;
use shakmaty::Chess;

pub use build_urls::EXPLORER_BASE_URL;
pub use error::{ExplorerError, FilterField};
pub use filter_online::{GameSpeed, OnlineFilter, PlayerColor, Rating};
pub use parse_position::{
    ExplorerOpening, OnlinePosition, PositionGame, PositionMove, PositionPlayer,
};
pub use port::{Endpoint, ExplorerHttp, ExplorerRequest, ExplorerToken};
pub use remember_source::{OnlineSettings, SETTINGS_KEY};

use crate::allow_network::RequestError;
use crate::query_position::PositionQuery;
use crate::run_jobs::Cancel;
use serde::{Deserialize, Serialize};
use store_cache::ExplorerCache;

/// Which games are asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnlineSource {
    /// Games of strong players over the board.
    Masters,
    /// Games played on Lichess; the server answers only signed-in users.
    Lichess,
}

/// One question about a position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineQuery {
    /// Which games are asked for.
    pub source: OnlineSource,
    /// The position on the board.
    pub position: Chess,
    /// Which of these games count.
    pub filter: OnlineFilter,
}

/// What the online explorer knows about the position on the board.
pub type OnlineState = PositionQuery<OnlineQuery, OnlinePosition, ExplorerError>;

/// The opening explorer with the answers of the last hours.
pub struct Explorer {
    source: Arc<dyn ExplorerHttp>,
    cache: Mutex<ExplorerCache>,
}

impl Explorer {
    /// Creates an explorer that asks `source`.
    pub fn new(source: Arc<dyn ExplorerHttp>) -> Self {
        Self {
            source,
            cache: Mutex::default(),
        }
    }

    fn cache(&self) -> MutexGuard<'_, ExplorerCache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The answer from the last hours, without asking the server.
    pub fn known(&self, query: &OnlineQuery, now: Duration) -> Option<OnlinePosition> {
        let url = build_urls::position_url(query).ok()?.url;
        self.cache().get(&url, now)
    }

    /// Asks the server what was played.
    ///
    /// # Errors
    ///
    /// Returns an error when the filter is not valid, the request fails or the answer is not
    /// understood.
    pub async fn explore(
        &self,
        query: &OnlineQuery,
        token: Option<ExplorerToken>,
        cancel: &Cancel,
    ) -> Result<OnlinePosition, ExplorerError> {
        let target = build_urls::position_url(query)?;
        let endpoint = target.endpoint;
        let body = self.fetch(target, token, cancel).await?;
        parse_position::parse_position(endpoint, &body, &query.position)
    }

    /// Keeps an answer for the next hours.
    pub fn remember(&self, query: &OnlineQuery, answer: &OnlinePosition, now: Duration) {
        if let Ok(target) = build_urls::position_url(query) {
            self.cache().insert(target.url, answer.clone(), now);
        }
    }

    /// Fetches one listed game.
    ///
    /// # Errors
    ///
    /// Returns an error when the game has no usable name, the request fails or the answer has no
    /// moves.
    pub async fn game(
        &self,
        source: OnlineSource,
        id: &str,
        cancel: &Cancel,
    ) -> Result<GameTree, ExplorerError> {
        let target = build_urls::game_url(source, id)?;
        let body = self.fetch(target, None, cancel).await?;
        let tree = parse_game(&String::from_utf8_lossy(&body)).tree;
        let has_moves = tree
            .children(tree.root())
            .is_some_and(|moves| !moves.is_empty());
        has_moves
            .then_some(tree)
            .ok_or_else(|| ExplorerError::InvalidResponse {
                message: "the answer has no moves".to_owned(),
            })
    }

    async fn fetch(
        &self,
        target: build_urls::Target,
        token: Option<ExplorerToken>,
        cancel: &Cancel,
    ) -> Result<Vec<u8>, ExplorerError> {
        if cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        let request = ExplorerRequest {
            endpoint: target.endpoint,
            url: target.url,
            token: token.filter(|token| !token.is_empty()),
        };
        self.source.fetch(request, cancel.clone()).await
    }
}
