#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::default_constructed_unit_structs,
    reason = "tests run async cases, assert many request details and check Default implementations"
)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountFlow, AccountHttp, AccountKey, AccountProfile,
    ArchiveRequest, ArchivesRequest, CallbackParams, DownloadCursor, DownloadOptions,
    DownloadedGame, LichessGamesRequest, LoopbackListener, OAuthCallback, PgnSink, ProfileRequest,
    Provider, RevokeRequest, TokenExchangeRequest, TokenStorage, TokenVault,
};
use kingfisher_app::run_jobs::Cancel;

use super::read::parse_callback;
use super::request::map_error;
use super::store::{delete_token, load_token, store_token};
use super::{ConnectAccountClient, DEFAULT_SERVICE, KeyringVault, LoopbackServer};
use crate::allow_network::RequestError;
use crate::allow_network::tests::{Reply, TestServer};

#[derive(Default)]
struct FakeVault {
    tokens: Mutex<HashMap<AccountKey, AccessToken>>,
    deleted: Mutex<Vec<AccountKey>>,
}

impl TokenVault for FakeVault {
    fn save(&self, key: &AccountKey, token: &AccessToken) -> TokenStorage {
        self.tokens
            .lock()
            .unwrap()
            .insert(key.clone(), token.clone());
        TokenStorage::Persisted
    }

    fn load(&self, key: &AccountKey) -> Option<AccessToken> {
        self.tokens.lock().unwrap().get(key).cloned()
    }

    fn delete(&self, key: &AccountKey) {
        self.deleted.lock().unwrap().push(key.clone());
        self.tokens.lock().unwrap().remove(key);
    }
}

#[derive(Default)]
struct FakeLoopbackState {
    params: Option<CallbackParams>,
}

struct FakeLoopback {
    state: Arc<Mutex<FakeLoopbackState>>,
}

impl FakeLoopback {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeLoopbackState::default())),
        }
    }
}

struct FakeCallback {
    state: Arc<Mutex<FakeLoopbackState>>,
    redirect_uri: String,
}

impl OAuthCallback for FakeCallback {
    fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    fn wait(
        self: Box<Self>,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>> {
        let params = self.state.lock().unwrap().params.take();
        Box::pin(async move { params.ok_or(AccountError::CallbackUnavailable) })
    }
}

impl LoopbackListener for FakeLoopback {
    fn bind(&self) -> Result<Box<dyn OAuthCallback>, AccountError> {
        Ok(Box::new(FakeCallback {
            state: Arc::clone(&self.state),
            redirect_uri: "http://127.0.0.1:4242/callback".to_owned(),
        }))
    }
}

#[derive(Default)]
struct RecordingSink {
    writes: Mutex<Vec<Vec<u8>>>,
    checkpoints: Mutex<Vec<DownloadCursor>>,
    fail: bool,
}

impl PgnSink for RecordingSink {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        if self.fail {
            return Err(AccountError::Storage);
        }
        self.writes.lock().unwrap().push(chunk.to_vec());
        Ok(())
    }

    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError> {
        self.checkpoints.lock().unwrap().push(cursor);
        Ok(())
    }
}

fn query_value(url: &str, name: &str) -> Option<String> {
    let parsed = url::Url::parse(url).unwrap();
    parsed
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

fn profile_request(provider: Provider, url: &str) -> ProfileRequest {
    ProfileRequest {
        provider,
        url: url.to_owned(),
        username: Some("Alice".to_owned()),
        token: Some(AccessToken::new("secret")),
    }
}

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_account_functions() {
    let server = TestServer::start(|_, _| Reply::ok("{}")).await;
    let http = server.client(NetworkPermission::new(false));
    let client = Arc::new(ConnectAccountClient::new(http));
    let vault = Arc::new(FakeVault::default());
    let key = AccountKey::new(Provider::Lichess, "Alice");
    vault
        .tokens
        .lock()
        .unwrap()
        .insert(key.clone(), AccessToken::new("secret"));
    let loopback = Arc::new(FakeLoopback::new());
    let flow = AccountFlow::new(client.clone(), vault.clone(), loopback.clone());

    let pending = flow.start_lichess_sign_in(None).unwrap();
    let state = query_value(pending.auth_url(), "state").unwrap();
    loopback.state.lock().unwrap().params = Some(CallbackParams {
        code: "code".to_owned(),
        state,
    });
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        flow.sign_in_with_token(AccessToken::new("token"), &Cancel::new())
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        flow.sign_in_chess_com("Alice", &Cancel::new()).await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        flow.load_session(Provider::Lichess, "Alice", &Cancel::new())
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        flow.load_session(Provider::ChessCom, "Alice", &Cancel::new())
            .await,
        Err(AccountError::NotAllowed)
    );
    let session = kingfisher_app::connect_account::AccountSession::new(
        Provider::Lichess,
        AccountProfile {
            username: "Alice".to_owned(),
            ..AccountProfile::default()
        },
        Some(AccessToken::new("token")),
        TokenStorage::SessionOnly,
    );
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: Arc::new(RecordingSink::default()),
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::NotAllowed)
    );
    let chess = kingfisher_app::connect_account::AccountSession::new(
        Provider::ChessCom,
        AccountProfile {
            username: "Alice".to_owned(),
            ..AccountProfile::default()
        },
        None,
        TokenStorage::NotApplicable,
    );
    assert_eq!(
        flow.download_games(
            &chess,
            DownloadOptions {
                since: None,
                sink: Arc::new(RecordingSink::default()),
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        flow.sign_out(&session, &Cancel::new()).await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(flow.sign_out(&chess, &Cancel::new()).await, Ok(()));

    assert_eq!(
        client
            .fetch_profile(
                profile_request(Provider::Lichess, "https://lichess.org/api/account"),
                Cancel::new(),
            )
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        client
            .exchange_code(
                TokenExchangeRequest {
                    url: "https://lichess.org/api/token".to_owned(),
                    client_id: "id".to_owned(),
                    code: "code".to_owned(),
                    redirect_uri: "http://127.0.0.1:1/callback".to_owned(),
                    code_verifier: "verifier".to_owned(),
                },
                Cancel::new(),
            )
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        client
            .revoke_token(
                RevokeRequest {
                    url: "https://lichess.org/api/token".to_owned(),
                    token: AccessToken::new("secret"),
                },
                Cancel::new(),
            )
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        client
            .list_archives(
                ArchivesRequest {
                    url: "https://api.chess.com/pub/player/alice/games/archives".to_owned(),
                },
                Cancel::new(),
            )
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        client
            .fetch_games(
                ArchiveRequest {
                    url: "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
                },
                Cancel::new(),
            )
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(
        client
            .stream_lichess_games(
                LichessGamesRequest {
                    url: "https://lichess.org/api/games/user/Alice".to_owned(),
                    token: None,
                },
                Cancel::new(),
                Arc::new(RecordingSink::default()),
            )
            .await,
        Err(AccountError::NotAllowed)
    );
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn profiles_use_expected_urls_auth_headers_and_parse_ratings() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/api/account" => {
            Reply::ok(br#"{"username":"Alice","title":"GM","perfs":{"blitz":{"rating":3000}}}"#)
        }
        "/api/user/Alice" => {
            Reply::ok(br#"{"username":"Alice","perfs":{"bullet":{"rating":2500}}}"#)
        }
        "/pub/player/alice/stats" => Reply::ok(br#"{"chess_blitz":{"last":{"rating":2000}}}"#),
        _ => Reply::status(404),
    })
    .await;
    let client = ConnectAccountClient::new(server.client(NetworkPermission::default()));
    let account = client
        .fetch_profile(
            profile_request(Provider::Lichess, "https://lichess.org/api/account"),
            Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(account.username, "Alice");
    assert_eq!(account.title.as_deref(), Some("GM"));
    assert_eq!(account.ratings.blitz, Some(3000));
    let user = client
        .fetch_profile(
            ProfileRequest {
                provider: Provider::Lichess,
                url: "https://lichess.org/api/user/Alice".to_owned(),
                username: None,
                token: None,
            },
            Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(user.ratings.bullet, Some(2500));
    let chess = client
        .fetch_profile(
            ProfileRequest {
                provider: Provider::ChessCom,
                url: "https://api.chess.com/pub/player/alice/stats".to_owned(),
                username: Some("Alice".to_owned()),
                token: None,
            },
            Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(chess.username, "Alice");
    assert_eq!(chess.ratings.blitz, Some(2000));
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].header("authorization"), Some("Bearer secret"));
    assert_eq!(requests[0].header("accept"), Some("application/json"));
    assert_eq!(requests[1].header("authorization"), None);
    assert_eq!(requests[2].header("authorization"), None);
}

#[tokio::test]
async fn oauth_exchange_posts_form_and_revocation_deletes_with_bearer() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/api/token" if request.method == "POST" => Reply::ok(br#"{"access_token":"fresh-token"}"#),
        "/api/token" if request.method == "DELETE" => Reply::ok("{}"),
        _ => Reply::status(500),
    })
    .await;
    let client = ConnectAccountClient::new(server.client(NetworkPermission::default()));
    let token = client
        .exchange_code(
            TokenExchangeRequest {
                url: "https://lichess.org/api/token".to_owned(),
                client_id: "client-id".to_owned(),
                code: "auth code".to_owned(),
                redirect_uri: "http://127.0.0.1:4444/callback".to_owned(),
                code_verifier: "verifier value".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(token.secret(), "fresh-token");
    client
        .revoke_token(
            RevokeRequest {
                url: "https://lichess.org/api/token".to_owned(),
                token: AccessToken::new("fresh-token"),
            },
            Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        client
            .revoke_token(
                RevokeRequest {
                    url: "https://lichess.org/api/token".to_owned(),
                    token: AccessToken::new(""),
                },
                Cancel::new(),
            )
            .await,
        Err(AccountError::InvalidToken)
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/api/token");
    assert_eq!(
        requests[0].header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(requests[0].header("accept"), Some("application/json"));
    let body = requests[0].body_text();
    assert!(body.contains("grant_type=authorization_code"));
    assert!(body.contains("client_id=client-id"));
    assert!(body.contains("code=auth+code"));
    assert!(body.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A4444%2Fcallback"));
    assert!(body.contains("code_verifier=verifier+value"));
    assert_eq!(requests[1].method, "DELETE");
    assert_eq!(
        requests[1].header("authorization"),
        Some("Bearer fresh-token")
    );
}

#[tokio::test]
async fn chess_com_archives_and_games_are_fetched_and_parsed() {
    let archive = "https://api.chess.com/pub/player/alice/games/2024/01";
    let server = TestServer::start(move |request, _| match request.path.as_str() {
        "/pub/player/alice/games/archives" => Reply::ok(format!(r#"{{"archives":["{archive}"]}}"#)),
        "/pub/player/alice/games/2024/01" => {
            Reply::ok(br#"{"games":[{"pgn":"1. e4","end_time":10}]}"#)
        }
        "/pub/player/alice/games/2024/02" => Reply::ok("not json"),
        _ => Reply::status(404),
    })
    .await;
    let client = ConnectAccountClient::new(server.client(NetworkPermission::default()));
    let archives = client
        .list_archives(
            ArchivesRequest {
                url: "https://api.chess.com/pub/player/alice/games/archives".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(archives, vec![archive.to_owned()]);
    let games = client
        .fetch_games(
            ArchiveRequest {
                url: "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
            },
            Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        games,
        vec![DownloadedGame {
            pgn: "1. e4".to_owned(),
            end_time: Some(10)
        }]
    );
    assert!(matches!(
        client
            .fetch_games(
                ArchiveRequest {
                    url: "https://api.chess.com/pub/player/alice/games/2024/02".to_owned(),
                },
                Cancel::new(),
            )
            .await,
        Err(AccountError::InvalidResponse { .. })
    ));
    assert_eq!(
        client
            .fetch_games(
                ArchiveRequest {
                    url: "http://api.chess.com/plain".to_owned(),
                },
                Cancel::new(),
            )
            .await,
        Err(AccountError::Malformed)
    );
    assert_eq!(server.requests().len(), 3);
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.header("accept") == Some("application/json"))
    );
}

#[tokio::test]
async fn lichess_games_stream_to_the_sink_and_report_sink_failures() {
    let server = TestServer::start(|_, _| Reply::ok("[Event \"A\"]\n*\n\n")).await;
    let client = ConnectAccountClient::new(server.client(NetworkPermission::default()));
    let sink = Arc::new(RecordingSink::default());
    client
        .stream_lichess_games(
            LichessGamesRequest {
                url: "https://lichess.org/api/games/user/Alice?since=5".to_owned(),
                token: Some(AccessToken::new("secret")),
            },
            Cancel::new(),
            sink.clone(),
        )
        .await
        .unwrap();
    assert_eq!(
        sink.writes.lock().unwrap().concat(),
        b"[Event \"A\"]\n*\n\n"
    );
    let failing = Arc::new(RecordingSink {
        fail: true,
        ..RecordingSink::default()
    });
    assert_eq!(
        client
            .stream_lichess_games(
                LichessGamesRequest {
                    url: "https://lichess.org/api/games/user/Alice".to_owned(),
                    token: None,
                },
                Cancel::new(),
                failing,
            )
            .await,
        Err(AccountError::Storage)
    );
    let requests = server.requests();
    assert_eq!(requests[0].path, "/api/games/user/Alice?since=5");
    assert_eq!(
        requests[0].header("accept"),
        Some("application/x-chess-pgn")
    );
    assert_eq!(requests[0].header("authorization"), Some("Bearer secret"));
    assert_eq!(requests[1].header("authorization"), None);
}

#[test]
fn every_request_error_maps_to_an_account_error() {
    let cases = [
        (RequestError::NotAllowed, AccountError::NotAllowed),
        (RequestError::Offline, AccountError::Offline),
        (RequestError::TimedOut, AccountError::TimedOut),
        (
            RequestError::RateLimited {
                retry_after: Some(Duration::from_secs(3)),
            },
            AccountError::RateLimited {
                retry_after: Some(Duration::from_secs(3)),
            },
        ),
        (
            RequestError::Status(503),
            AccountError::Status { status: 503 },
        ),
        (RequestError::TooLarge, AccountError::TooLarge),
        (RequestError::Cancelled, AccountError::Cancelled),
        (RequestError::Malformed, AccountError::Malformed),
    ];
    for (input, expected) in cases {
        assert_eq!(map_error(&input), expected);
    }
}

async fn send_raw(address: SocketAddr, raw: &[u8]) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(raw).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

fn address_of(redirect_uri: &str) -> SocketAddr {
    redirect_uri
        .strip_prefix("http://")
        .unwrap()
        .strip_suffix("/callback")
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
async fn loopback_server_ignores_bad_callbacks_then_returns_the_valid_one() {
    let server = LoopbackServer::new();
    assert!(format!("{server:?}").contains("LoopbackServer"));
    let second = LoopbackServer::default().bind().unwrap();
    let first = server.bind().unwrap();
    assert_ne!(first.redirect_uri(), second.redirect_uri());
    let redirect = first.redirect_uri().to_owned();
    assert!(redirect.starts_with("http://127.0.0.1:"));
    assert!(redirect.ends_with("/callback"));
    let address = address_of(&redirect);
    let task = tokio::spawn(async move { first.wait(Cancel::new()).await });

    let bad = send_raw(
        address,
        b"POST /callback?code=a&state=b HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(bad.starts_with("HTTP/1.1 400 Bad Request"));
    let missing = send_raw(address, b"GET /callback?code=a HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(missing.starts_with("HTTP/1.1 400 Bad Request"));
    let wrong_path = send_raw(
        address,
        b"GET /wrong?code=a&state=b HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(wrong_path.starts_with("HTTP/1.1 400 Bad Request"));
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.shutdown().await.unwrap();
    let valid = send_raw(
        address,
        b"GET /callback?code=auth-code&state=state-value HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(valid.starts_with("HTTP/1.1 200 OK"));
    assert!(valid.contains("authorized"));
    let params = task.await.unwrap().unwrap();
    assert_eq!(
        params,
        CallbackParams {
            code: "auth-code".to_owned(),
            state: "state-value".to_owned(),
        }
    );
}

#[tokio::test]
async fn loopback_server_can_be_cancelled_and_rejects_oversized_headers() {
    let callback = LoopbackServer::new().bind().unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(callback.wait(cancel).await, Err(AccountError::Cancelled));

    let callback = LoopbackServer::new().bind().unwrap();
    let redirect = callback.redirect_uri().to_owned();
    let address = address_of(&redirect);
    let task = tokio::spawn(async move { callback.wait(Cancel::new()).await });
    let huge = vec![b'a'; 17 * 1024];
    let response = send_raw(address, &huge).await;
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    assert_eq!(task.await.unwrap(), Err(AccountError::CallbackUnavailable));
}

#[test]
fn callback_parser_requires_get_callback_and_nonempty_parameters() {
    assert_eq!(parse_callback(b""), None);
    assert_eq!(parse_callback(b"GET /callback HTTP/1.1\r\n\r\n"), None);
    assert_eq!(
        parse_callback(b"GET /callback?code=a&state=b HTTP/1.1\r\n\r\n"),
        Some(CallbackParams {
            code: "a".to_owned(),
            state: "b".to_owned(),
        })
    );
    assert_eq!(
        parse_callback(b"GET /callback?code=&state=b HTTP/1.1\r\n\r\n"),
        None
    );
    assert_eq!(
        parse_callback(b"GET /callback?code=a&state= HTTP/1.1\r\n\r\n"),
        None
    );
    assert_eq!(parse_callback(&[0xff, 0xfe]), None);
}

fn mock_entry(service: &str, user: &str) -> keyring::Entry {
    keyring::Entry {
        inner: keyring_core::Entry::new(service, user).unwrap(),
    }
}

#[test]
fn keyring_helpers_store_load_delete_and_degrade_to_session_only() {
    keyring_core::set_default_store(keyring_core::mock::Store::new().unwrap());
    let entry = mock_entry("service", "lichess:alice");
    let token = AccessToken::new("secret-token");
    assert_eq!(store_token(Some(entry), &token), TokenStorage::Persisted);
    let loaded = load_token(Some(mock_entry("service", "lichess:alice"))).unwrap();
    assert_eq!(loaded.secret(), "secret-token");
    delete_token(Some(mock_entry("service", "lichess:alice")));
    assert_eq!(
        load_token(Some(mock_entry("service", "lichess:alice"))),
        None
    );
    delete_token(Some(mock_entry("service", "lichess:alice")));
    delete_token(None);
    assert_eq!(store_token(None, &token), TokenStorage::SessionOnly);
    assert_eq!(load_token(None), None);

    let failing = mock_entry("service", "failing");
    let credential = failing
        .inner
        .as_any()
        .downcast_ref::<keyring_core::mock::Cred>()
        .unwrap();
    credential.set_error(keyring_core::Error::NoEntry);
    assert_eq!(
        store_token(Some(failing), &token),
        TokenStorage::SessionOnly
    );
    let failing = mock_entry("service", "failing-load");
    let credential = failing
        .inner
        .as_any()
        .downcast_ref::<keyring_core::mock::Cred>()
        .unwrap();
    credential.set_error(keyring_core::Error::NoEntry);
    assert_eq!(load_token(Some(failing)), None);

    let vault = KeyringVault::new();
    assert_eq!(vault.service(), DEFAULT_SERVICE);
    assert_eq!(KeyringVault::default().service(), DEFAULT_SERVICE);
    let custom = KeyringVault::with_service("other-service");
    assert_eq!(custom.service(), "other-service");
    assert!(format!("{custom:?}").contains("other-service"));
}
