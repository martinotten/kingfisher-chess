#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases"
)]

use std::sync::Arc;

use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::find_fide_player::{FideError, FideList};
use kingfisher_app::run_jobs::Cancel;

use super::FideClient;
use crate::allow_network::tests::{Reply, TestServer};

fn list(server: &TestServer, permission: NetworkPermission) -> FideList {
    FideList::new(Arc::new(FideClient::new(server.client(permission))))
}

#[tokio::test]
async fn a_search_asks_once_for_the_encoded_name() {
    let body = br#"[{"id":1503014,"name":"Carlsen, Magnus"}]"#;
    let server = TestServer::start(|_, _| Reply::ok(body.to_vec())).await;
    let list = list(&server, NetworkPermission::default());
    let found = list.find("Carlsen, Magnus", &Cancel::new()).await.unwrap();
    assert_eq!(found.len(), 1);
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/api/fide/player?q=carlsen+magnus");
    assert_eq!(requests[0].header("accept"), Some("application/json"));
}

#[tokio::test]
async fn nothing_is_sent_while_the_network_is_off() {
    let server = TestServer::start(|_, _| Reply::ok("[]")).await;
    let list = list(&server, NetworkPermission::new(false));
    let error = list.find("Carlsen", &Cancel::new()).await.unwrap_err();
    assert_eq!(error, FideError::Request(RequestError::NotAllowed));
    assert_eq!(server.connections(), 0);
}
