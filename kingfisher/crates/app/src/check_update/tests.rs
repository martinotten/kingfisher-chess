#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many release fixtures in one place"
)]

use std::cmp::Ordering;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

use super::*;

struct FakeUpdates {
    responses: Mutex<VecDeque<Result<Vec<u8>, UpdateError>>>,
    requests: Mutex<Vec<UpdateRequest>>,
}

impl FakeUpdates {
    fn new(responses: Vec<Result<Vec<u8>, UpdateError>>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn requests(&self) -> Vec<UpdateRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl UpdateHttp for FakeUpdates {
    fn fetch(
        &self,
        request: UpdateRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, UpdateError>> {
        let _ = cancel;
        self.requests.lock().unwrap().push(request);
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(b"[]".to_vec()));
        Box::pin(async move { response })
    }
}

#[test]
fn version_parsing_handles_prefixes_build_and_prerelease() {
    let plain = Version::parse("1.2.3").unwrap();
    assert_eq!(plain, Version::parse("v1.2.3").unwrap());
    assert_eq!(plain, Version::parse("V1.2.3+build.5").unwrap());
    assert_eq!(Version::parse(" 1.2.3 "), Some(plain));
    assert!(Version::parse("1.2").is_none());
    assert!(Version::parse("1.2.3.4").is_none());
    assert!(Version::parse("1.2.x").is_none());
    assert!(Version::parse("").is_none());
    assert!(Version::parse("1.2.3-").is_none());
    assert!(Version::parse("1.2.3-a..b").is_none());
    assert!(Version::parse("1.2.3-.a").is_none());
}

#[test]
fn version_comparison_follows_semver_precedence() {
    assert_eq!(compare_versions("1.0.0", "1.0.0"), Some(Ordering::Equal));
    assert_eq!(compare_versions("2.0.0", "1.9.9"), Some(Ordering::Greater));
    assert_eq!(compare_versions("1.2.0", "1.1.9"), Some(Ordering::Greater));
    assert_eq!(compare_versions("1.1.0", "1.1.1"), Some(Ordering::Less));
    assert_eq!(compare_versions("1.0", "1.0.0"), None);
    assert_eq!(
        compare_versions("v0.16.2", "0.16.1"),
        Some(Ordering::Greater)
    );
    assert_eq!(compare_versions("0.16.1", "0.16.1"), Some(Ordering::Equal));
    assert_eq!(compare_versions("0.16.0", "0.16.1"), Some(Ordering::Less));
    assert_eq!(
        compare_versions("1.0.0", "1.0.0-rc.1"),
        Some(Ordering::Greater)
    );
    assert_eq!(
        compare_versions("1.0.0-rc.1", "1.0.0"),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_versions("1.0.0-alpha", "1.0.0-alpha.1"),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_versions("1.0.0-alpha.1", "1.0.0-alpha.beta"),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_versions("1.0.0-alpha.beta", "1.0.0-beta"),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_versions("1.0.0-beta.2", "1.0.0-beta.11"),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_versions("1.0.0-rc.1", "1.0.0-beta.11"),
        Some(Ordering::Greater)
    );
    assert_eq!(
        compare_versions("1.0.0-alpha.1", "1.0.0-alpha.1"),
        Some(Ordering::Equal)
    );
    assert_eq!(
        compare_versions("1.0.0-2", "1.0.0-10"),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_versions("1.0.0-alpha", "1.0.0-1"),
        Some(Ordering::Greater)
    );
    assert_eq!(
        compare_versions("1.0.0-1", "1.0.0-alpha"),
        Some(Ordering::Less)
    );
}

#[test]
fn channels_have_distinct_prefixes_and_default_to_stable() {
    assert_eq!(UpdateChannel::default(), UpdateChannel::Stable);
    assert_eq!(UpdateChannel::Stable.tag_prefix(), "kingfisher-chess-v");
    assert_eq!(UpdateChannel::Preview.tag_prefix(), "gpui-v");
}

#[test]
fn repository_validates_segments_and_builds_urls() {
    let repo = Repository::default();
    assert_eq!(repo, Repository::kingfisher());
    assert_eq!(repo.owner, "martinotten");
    assert_eq!(repo.name, "kingfisher-chess");
    assert_eq!(
        repo.releases_url(),
        "https://api.github.com/repos/martinotten/kingfisher-chess/releases?per_page=30"
    );
    assert_eq!(
        repo.release_base(),
        "https://github.com/martinotten/kingfisher-chess/releases"
    );
    let custom = Repository::new("owner-name", "repo_name.2").unwrap();
    assert!(custom.releases_url().contains("/owner-name/repo_name.2/"));
    for bad in ["", ".", "..", "a/b", "a b", "a?b", &"x".repeat(101)] {
        assert_eq!(
            Repository::new(bad, "repo"),
            Err(UpdateError::InvalidRepository),
            "{bad}"
        );
    }
    assert_eq!(
        Repository::new("owner", "bad/name"),
        Err(UpdateError::InvalidRepository)
    );
    assert!(Repository::new("o", "r").is_ok());
    assert!(Repository::new(&"a".repeat(100), "r").is_ok());
}

#[tokio::test]
async fn stable_channel_selects_newest_matching_release_and_falls_back_url() {
    let body = br#"[
        {"tag_name":"v9.0.0","draft":false,"html_url":"https://github.com/x/y/releases/tag/v9.0.0"},
        {"tag_name":"kingfisher-chess-v9.9.9","draft":true,"html_url":"https://github.com/x/y/releases/tag/kingfisher-chess-v9.9.9"},
        {"tag_name":"kingfisher-chess-v0.16.0","draft":false,"html_url":"http://insecure.test/tag"},
        {"tag_name":"kingfisher-chess-v0.17.0","draft":false},
        {"tag_name":"gpui-v9.0.0","draft":false},
        {"tag_name":"kingfisher-chess-vbroken","draft":false},
        {"tag_name":"kingfisher-chess-v0.16.5","draft":false,"html_url":"https://github.com/martinotten/kingfisher-chess/releases/tag/kingfisher-chess-v0.16.5"},
        {"tag_name":"kingfisher-chess-v0.16.4","draft":false,"html_url":"https://example.test/old"}
    ]"#;
    let source = FakeUpdates::new(vec![Ok(body.to_vec())]);
    let repo = Repository::new("acme", "app").unwrap();
    let checker = UpdateChecker::new(source.clone(), repo.clone());
    assert_eq!(checker.repository(), &repo);
    let outcome = checker
        .check(UpdateChannel::Stable, "0.16.1", &Cancel::new())
        .await
        .unwrap();
    assert_eq!(
        outcome,
        UpdateOutcome::Available {
            version: "0.17.0".to_owned(),
            release_url: "https://github.com/acme/app/releases/tag/kingfisher-chess-v0.17.0"
                .to_owned()
        }
    );
    let requests = source.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, repo.releases_url());
}

#[tokio::test]
async fn preview_channel_uses_its_prefix_and_prefers_https_html_url() {
    let body = br#"[
        {"tag_name":"kingfisher-chess-v5.0.0","draft":false},
        {"tag_name":"gpui-v0.2.0","draft":false,"html_url":"https://github.com/martinotten/kingfisher-chess/releases/tag/gpui-v0.2.0"},
        {"tag_name":"gpui-v0.2.1-beta.1","draft":false,"html_url":"https://github.com/martinotten/kingfisher-chess/releases/tag/gpui-v0.2.1-beta.1"},
        {"tag_name":"gpui-v0.2.1-beta.2","draft":true}
    ]"#;
    let source = FakeUpdates::new(vec![Ok(body.to_vec())]);
    let checker = UpdateChecker::new(source, Repository::default());
    let outcome = checker
        .check(UpdateChannel::Preview, "0.2.0", &Cancel::new())
        .await
        .unwrap();
    assert_eq!(
        outcome,
        UpdateOutcome::Available {
            version: "0.2.1-beta.1".to_owned(),
            release_url:
                "https://github.com/martinotten/kingfisher-chess/releases/tag/gpui-v0.2.1-beta.1"
                    .to_owned()
        }
    );
}

#[tokio::test]
async fn up_to_date_and_no_release_outcomes() {
    let body = br#"[{"tag_name":"kingfisher-chess-v1.0.0","draft":false}]"#;
    let source = FakeUpdates::new(vec![
        Ok(body.to_vec()),
        Ok(br#"[{"tag_name":"v1.0.0","draft":false}]"#.to_vec()),
        Ok(br#"[{"tag_name":"kingfisher-chess-v0.9.0","draft":false}]"#.to_vec()),
    ]);
    let checker = UpdateChecker::new(source, Repository::default());
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "v1.0.0", &Cancel::new())
            .await,
        Ok(UpdateOutcome::UpToDate {
            current: "v1.0.0".to_owned()
        })
    );
    assert_eq!(
        checker
            .check(UpdateChannel::Preview, "1.0.0", &Cancel::new())
            .await,
        Ok(UpdateOutcome::NoRelease)
    );
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
            .await,
        Ok(UpdateOutcome::UpToDate {
            current: "1.0.0".to_owned()
        })
    );
}

#[tokio::test]
async fn empty_release_array_is_no_release() {
    let source = FakeUpdates::new(vec![Ok(b"[]".to_vec())]);
    let checker = UpdateChecker::new(source, Repository::default());
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
            .await,
        Ok(UpdateOutcome::NoRelease)
    );
}

#[tokio::test]
async fn invalid_current_version_or_cancel_stops_before_fetch() {
    let source = FakeUpdates::new(Vec::new());
    let checker = UpdateChecker::new(source.clone(), Repository::default());
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "bad", &Cancel::new())
            .await,
        Err(UpdateError::InvalidVersion {
            version: "bad".to_owned()
        })
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        checker.check(UpdateChannel::Stable, "1.0.0", &cancel).await,
        Err(UpdateError::Request(RequestError::Cancelled))
    );
    assert!(source.requests().is_empty());
}

#[tokio::test]
async fn invalid_release_responses_and_port_errors_are_reported() {
    let source = FakeUpdates::new(vec![
        Ok(b"not json".to_vec()),
        Ok(br#"{"tag_name":"x"}"#.to_vec()),
        Ok(br#"[123, null, {"tag_name": 4}, {"tag_name":"kingfisher-chess-v1.0.0","draft":false}]"#.to_vec()),
        Err(UpdateError::Request(crate::allow_network::RequestError::Offline)),
    ]);
    let checker = UpdateChecker::new(source, Repository::default());
    let error = checker
        .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
        .await
        .unwrap_err();
    assert!(matches!(error, UpdateError::InvalidResponse { .. }));
    let error = checker
        .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(
        error,
        UpdateError::InvalidResponse {
            message: "release response was not a list".to_owned()
        }
    );
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
            .await,
        Ok(UpdateOutcome::UpToDate {
            current: "1.0.0".to_owned()
        })
    );
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
            .await,
        Err(UpdateError::Request(
            crate::allow_network::RequestError::Offline
        ))
    );
}

#[tokio::test]
async fn release_urls_from_other_repositories_are_replaced() {
    let body = br#"[
        {"tag_name":"kingfisher-chess-v3.0.0","draft":false,
         "html_url":"https://github.com/evil/fork/releases/tag/kingfisher-chess-v3.0.0"},
        {"tag_name":"kingfisher-chess-v2.0.0","draft":false,
         "html_url":"https://github.com/acme/app/releases/tag/other"}
    ]"#;
    let source = FakeUpdates::new(vec![
        Ok(body.to_vec()),
        Ok(br#"[
        {"tag_name":"kingfisher-chess-v2.0.0","draft":false,
         "html_url":"https://github.com/acme/app/releases/tag/kingfisher-chess-v2.0.0"}
    ]"#
        .to_vec()),
    ]);
    let repo = Repository::new("acme", "app").unwrap();
    let checker = UpdateChecker::new(source, repo);
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "1.0.0", &Cancel::new())
            .await,
        Ok(UpdateOutcome::Available {
            version: "3.0.0".to_owned(),
            release_url: "https://github.com/acme/app/releases/tag/kingfisher-chess-v3.0.0"
                .to_owned()
        })
    );
    assert_eq!(
        checker
            .check(UpdateChannel::Stable, "2.0.0", &Cancel::new())
            .await,
        Ok(UpdateOutcome::UpToDate {
            current: "2.0.0".to_owned()
        })
    );
}

#[test]
fn update_errors_have_clear_messages() {
    let cases = [
        (UpdateError::InvalidRepository, "repository"),
        (
            UpdateError::InvalidVersion {
                version: "x".to_owned(),
            },
            "semantic",
        ),
        (
            UpdateError::InvalidResponse {
                message: "bad".to_owned(),
            },
            "bad",
        ),
    ];
    for (error, needle) in cases {
        assert!(error.to_string().contains(needle), "{error}");
    }
}

#[test]
fn only_a_newer_release_has_a_page_to_open() {
    let page = "https://github.com/a/b/releases/tag/c";
    let newer = UpdateState::from_answer(Ok(UpdateOutcome::Available {
        version: "2.0.0".to_owned(),
        release_url: page.to_owned(),
    }));
    assert_eq!(newer.release_page(), Some(page));
    let nothing = UpdateState::from_answer(Ok(UpdateOutcome::NoRelease));
    assert_eq!(nothing, UpdateState::Checked(UpdateOutcome::NoRelease));
    assert_eq!(nothing.release_page(), None);
    let failed = UpdateState::from_answer(Err(RequestError::Offline.into()));
    assert_eq!(failed, UpdateState::Failed(RequestError::Offline.into()));
}

fn compare_versions(candidate: &str, current: &str) -> Option<Ordering> {
    Some(Version::parse(candidate)?.cmp(&Version::parse(current)?))
}
