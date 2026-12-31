//! Asking a server for the game behind a link.

use std::sync::Arc;

use kingfisher_domain::game_tree::GameTree;

use super::convert_moves::pgn_of_answer;
use super::error::PasteError;
use super::parse_link::GameLink;
use super::port::{LinkHttp, LinkRequest};
use super::read_games;
use crate::run_jobs::Cancel;

/// Fetches games by their link.
pub struct GameFetcher {
    http: Arc<dyn LinkHttp>,
}

impl GameFetcher {
    /// Creates a fetcher that asks through `http`.
    pub fn new(http: Arc<dyn LinkHttp>) -> Self {
        Self { http }
    }

    /// The game behind `link`.
    ///
    /// # Errors
    ///
    /// Returns why there is no game.
    pub async fn fetch(&self, link: &GameLink, cancel: &Cancel) -> Result<GameTree, PasteError> {
        let answer = self.http.fetch(request_for(link), cancel.clone()).await?;
        let pgn = match link {
            GameLink::Lichess(_) => String::from_utf8_lossy(&answer).into_owned(),
            GameLink::ChessCom { .. } => pgn_of_answer(&answer)?,
        };
        let game = read_games(&pgn).into_iter().next();
        game.ok_or(PasteError::UnreadableAnswer)
    }
}

fn request_for(link: &GameLink) -> LinkRequest {
    match link {
        GameLink::Lichess(id) => LinkRequest {
            url: format!("https://lichess.org/game/export/{id}"),
            accept: "application/x-chess-pgn",
        },
        GameLink::ChessCom { id, daily } => {
            let kind = if *daily { "daily" } else { "live" };
            LinkRequest {
                url: format!("https://www.chess.com/callback/{kind}/game/{id}"),
                accept: "application/json",
            }
        }
    }
}
