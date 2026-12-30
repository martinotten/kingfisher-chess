#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::sync::Arc;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::check_update::{
    Repository, UpdateChannel, UpdateChecker, UpdateError, UpdateHttp, UpdateOutcome, UpdateRequest,
};
use kingfisher_app::run_jobs::Cancel;

use super::UpdateClient;
use crate::allow_network::tests::{Reply, TestServer};
use kingfisher_app::allow_network::RequestError;

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_update_functions() {
    let server = TestServer::start(|_, _| Reply::ok("[]")).await;
    let client = Arc::new(UpdateClient::new(
        server.client(NetworkPermission::new(false)),
    ));
    let checker = UpdateChecker::new(client.clone(), Repository::default());
    let error = checker
        .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(error, UpdateError::Request(RequestError::NotAllowed));
    let error = client
        .fetch(
            UpdateRequest {
                url: "https://api.github.com/repos/x/y/releases".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, UpdateError::Request(RequestError::NotAllowed));
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn update_check_requests_release_list_with_github_accept_header() {
    let body = br#"[{"tag_name":"kingfisher-chess-v2.0.0","draft":false}]"#;
    let server = TestServer::start(|_, _| Reply::ok(body.to_vec())).await;
    let client = Arc::new(UpdateClient::new(
        server.client(NetworkPermission::default()),
    ));
    let repo = Repository::new("owner", "repo").unwrap();
    let checker = UpdateChecker::new(client, repo);
    let outcome = checker
        .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
        .await
        .unwrap();
    assert_eq!(
        outcome,
        UpdateOutcome::Available {
            version: "2.0.0".to_owned(),
            release_url: "https://github.com/owner/repo/releases/tag/kingfisher-chess-v2.0.0"
                .to_owned()
        }
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/repos/owner/repo/releases?per_page=30");
    assert_eq!(
        requests[0].header("accept"),
        Some("application/vnd.github+json")
    );
    assert!(
        requests[0]
            .header("user-agent")
            .unwrap()
            .starts_with("Kingfisher/")
    );
}

#[tokio::test]
async fn update_http_errors_map_to_flow_errors_and_never_download() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/status" => Reply::status(403),
        _ => Reply::status(429),
    })
    .await;
    let client = Arc::new(UpdateClient::new(
        server.client(NetworkPermission::default()),
    ));
    let error = client
        .fetch(
            UpdateRequest {
                url: "https://api.github.com/status".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, UpdateError::Request(RequestError::Status(403)));
    let error = client
        .fetch(
            UpdateRequest {
                url: "https://api.github.com/limited".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        error,
        UpdateError::Request(RequestError::RateLimited { retry_after: None })
    );
    let error = client
        .fetch(
            UpdateRequest {
                url: "http://api.github.com/plain".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, UpdateError::Request(RequestError::Malformed));
    assert_eq!(server.requests().len(), 2);
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.method == "GET")
    );
}
