#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases; production runtimes belong to desktop"
)]

use kingfisher_app::allow_network::{NetworkPermission, RequestError};

use super::*;
use crate::allow_network::tests::{Reply, TestServer};

async fn fetch(server: &TestServer, allowed: bool) -> Result<Vec<u8>, PasteError> {
    let client = LinkClient::new(server.client(NetworkPermission::new(allowed)));
    let request = LinkRequest {
        url: "https://lichess.org/game/export/abc".to_owned(),
        accept: "application/x-chess-pgn",
    };
    client.fetch(request, Cancel::new()).await
}

#[tokio::test]
async fn a_game_is_asked_for_in_the_wanted_format() {
    let server = TestServer::start(|_, _| Reply::ok("1. e4 *")).await;
    assert_eq!(fetch(&server, true).await.unwrap(), b"1. e4 *");
    let requests = server.requests();
    assert_eq!(requests[0].path, "/game/export/abc");
    assert_eq!(
        requests[0].header("accept"),
        Some("application/x-chess-pgn")
    );
}

#[tokio::test]
async fn a_missing_game_and_a_missing_permission_are_told_apart() {
    let server = TestServer::start(|_, _| Reply::status(404)).await;
    let refused = fetch(&server, false).await;
    assert_eq!(refused, Err(RequestError::NotAllowed.into()));
    assert_eq!(server.connections(), 0);
    assert_eq!(fetch(&server, true).await, Err(PasteError::GameNotFound));
}
