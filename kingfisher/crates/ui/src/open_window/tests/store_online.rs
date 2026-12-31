//! Servers for the online explorer and the tablebase that answer from memory.

use futures_util::future::{BoxFuture, ready};
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::explore_online::{Explorer, ExplorerError, ExplorerHttp, ExplorerRequest};
use kingfisher_app::probe_tablebase::{Tablebase, TablebaseError, TablebaseHttp, TablebaseRequest};
use kingfisher_app::run_jobs::Cancel;

use super::*;
use crate::open_window::OnlinePorts;

/// What the server says about a position: one move and one game.
const POSITION: &str = r#"{"white": 5, "draws": 3, "black": 2,
    "moves": [{"uci": "e2e4", "white": 5, "draws": 3, "black": 2, "averageRating": 2700}],
    "topGames": [{"uci": "e2e4", "id": "abcdefgh", "winner": "white", "year": 2025,
        "white": {"name": "Carlsen", "rating": 2839},
        "black": {"name": "Nakamura", "rating": 2816}}]}"#;
const GAME: &str = "[White \"Carlsen\"]\n[Black \"Nakamura\"]\n\n1. e4 e5 2. Nf3 1-0\n";
const ENDGAME: &str = r#"{"category": "win", "dtm": 1, "moves": [
    {"uci": "h7h8q", "category": "loss", "dtm": 0, "dtz": 0}]}"#;

#[derive(Default)]
pub(super) struct FakeOnline {
    asked: Mutex<Vec<String>>,
    tokens: Mutex<Vec<String>>,
    pub(super) failure: Mutex<Option<RequestError>>,
}

impl FakeOnline {
    pub(super) fn ports(self: &Arc<Self>) -> OnlinePorts {
        OnlinePorts {
            explorer: Arc::new(Explorer::new(Arc::clone(self) as Arc<dyn ExplorerHttp>)),
            tablebase: Arc::new(Tablebase::new(Arc::clone(self) as Arc<dyn TablebaseHttp>)),
        }
    }

    /// Takes the paths asked for since the last call.
    pub(super) fn take_asked(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.asked))
    }

    /// Takes the authorizations sent since the last call.
    pub(super) fn take_tokens(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.tokens))
    }

    fn answer(&self, url: &str) -> Result<Vec<u8>, RequestError> {
        let (address, _) = url.split_once('?').unwrap_or((url, ""));
        lock(&self.asked).push(address.trim_start_matches("https://").to_owned());
        if let Some(failure) = lock(&self.failure).clone() {
            return Err(failure);
        }
        let body = match address {
            game if game.contains("/pgn/") || game.contains("/export/") => GAME,
            endgame if endgame.contains("tablebase") => ENDGAME,
            _ => POSITION,
        };
        Ok(body.as_bytes().to_vec())
    }
}

impl ExplorerHttp for FakeOnline {
    fn fetch(
        &self,
        request: ExplorerRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        let authorization = request.token.and_then(|token| token.authorization_header());
        lock(&self.tokens).extend(authorization);
        Box::pin(ready(
            self.answer(&request.url).map_err(ExplorerError::from),
        ))
    }
}

impl TablebaseHttp for FakeOnline {
    fn fetch(
        &self,
        request: TablebaseRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, TablebaseError>> {
        Box::pin(ready(
            self.answer(&request.url).map_err(TablebaseError::from),
        ))
    }
}
