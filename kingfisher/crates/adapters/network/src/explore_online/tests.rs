#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases; production runtimes belong to desktop"
)]

use kingfisher_app::allow_network::{NetworkPermission, RequestError};

use super::*;
use crate::allow_network::tests::{Reply, TestServer};

fn request(endpoint: Endpoint, path: &str, token: Option<&str>) -> ExplorerRequest {
    ExplorerRequest {
        endpoint,
        url: format!("https://explorer.lichess.org{path}"),
        token: token.map(ExplorerToken::new),
    }
}

async fn fetch(
    client: &ExplorerClient,
    request: ExplorerRequest,
) -> Result<Vec<u8>, ExplorerError> {
    client.fetch(request, Cancel::new()).await
}

#[tokio::test]
async fn numbers_are_asked_for_as_json_and_games_as_pgn() {
    let server = TestServer::start(|_, _| Reply::ok("answer")).await;
    let client = ExplorerClient::new(server.client(NetworkPermission::default()));
    let numbers = request(Endpoint::Lichess, "/lichess?fen=x", Some("secret"));
    assert_eq!(fetch(&client, numbers).await.unwrap(), b"answer");
    let game = request(Endpoint::Game, "/masters/pgn/abc", None);
    assert_eq!(fetch(&client, game).await.unwrap(), b"answer");
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        (requests[0].method.as_str(), requests[0].path.as_str()),
        ("GET", "/lichess?fen=x")
    );
    assert_eq!(requests[0].header("accept"), Some("application/json"));
    assert_eq!(requests[0].header("authorization"), Some("Bearer secret"));
    assert_eq!(
        requests[1].header("accept"),
        Some("application/x-chess-pgn")
    );
    assert_eq!(requests[1].header("authorization"), None);
}

#[tokio::test]
async fn without_permission_no_connection_is_made() {
    let server = TestServer::start(|_, _| Reply::ok("{}")).await;
    let client = ExplorerClient::new(server.client(NetworkPermission::new(false)));
    let refused = fetch(&client, request(Endpoint::Masters, "/masters", None)).await;
    assert_eq!(refused, Err(RequestError::NotAllowed.into()));
    assert_eq!(server.connections(), 0);
}

#[tokio::test]
async fn a_refusal_of_the_server_keeps_its_status() {
    let server = TestServer::start(|_, _| Reply::status(401)).await;
    let client = ExplorerClient::new(server.client(NetworkPermission::default()));
    let refused = fetch(&client, request(Endpoint::Lichess, "/lichess", None)).await;
    assert!(refused.unwrap_err().needs_sign_in());
}

#[test]
fn a_request_never_shows_its_token() {
    let debug = format!("{:?}", request(Endpoint::Lichess, "/x", Some("hidden")));
    assert!(!debug.contains("hidden") && debug.contains("redacted"));
}
