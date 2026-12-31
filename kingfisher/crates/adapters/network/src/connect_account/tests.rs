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

use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountFlow, AccountHttp, AccountKey, AccountProfile,
    ArchiveRequest, ArchivesRequest, CallbackPage, CallbackParams, CallbackRequest, DownloadCursor,
    DownloadOptions, DownloadedGame, GameFilter, LichessGamesRequest, LoopbackListener,
    OAuthCallback, PgnSink, ProfileRequest, Provider, RevokeRequest, TokenExchangeRequest,
    TokenStorage, TokenVault,
};
use kingfisher_app::run_jobs::Cancel;

use super::store_token::{delete_token, load_token, store_token};
use super::wait_callback::{CallbackQuery, parse_callback};
use super::{ConnectAccountClient, KeyringVault, LoopbackServer};
use crate::allow_network::tests::{Reply, TestServer};

#[derive(Default)]
struct FakeVault {
    tokens: Mutex<HashMap<AccountKey, AccessToken>>,
    deleted: Mutex<Vec<AccountKey>>,
}

impl TokenVault for FakeVault {
    fn save(
        &self,
        key: AccountKey,
        token: AccessToken,
    ) -> BoxFuture<'static, Result<TokenStorage, AccountError>> {
        self.tokens.lock().unwrap().insert(key, token);
        Box::pin(async move { Ok(TokenStorage::Persisted) })
    }

    fn load(
        &self,
        key: AccountKey,
    ) -> BoxFuture<'static, Result<Option<AccessToken>, AccountError>> {
        let token = self.tokens.lock().unwrap().get(&key).cloned();
        Box::pin(async move { Ok(token) })
    }

    fn delete(&self, key: AccountKey) -> BoxFuture<'static, Result<(), AccountError>> {
        self.deleted.lock().unwrap().push(key.clone());
        self.tokens.lock().unwrap().remove(&key);
        Box::pin(async move { Ok(()) })
    }
}

#[derive(Default)]
struct FakeLoopbackState {
    params: Option<Result<CallbackParams, AccountError>>,
    requests: Vec<CallbackRequest>,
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
        request: CallbackRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>> {
        let mut state = self.state.lock().unwrap();
        state.requests.push(request);
        let params = state
            .params
            .take()
            .unwrap_or(Err(AccountError::CallbackUnavailable));
        Box::pin(async move { params })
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

fn page() -> CallbackPage {
    CallbackPage::new("You can close this window.", "Sign-in failed.")
}

async fn timed<F: std::future::Future>(future: F) -> F::Output {
    match tokio::time::timeout(Duration::from_secs(2), future).await {
        Ok(value) => value,
        Err(_) => panic!("operation timed out"),
    }
}

#[tokio::test]
async fn permission_off_makes_zero_connections_for_all_account_functions() {
    let server = TestServer::start(|_, _| Reply::ok("{}")).await;
    let http = server.client(NetworkPermission::new(false));
    let client = Arc::new(ConnectAccountClient::new(http));
    assert!(format!("{client:?}").contains("ConnectAccountClient"));
    let vault = Arc::new(FakeVault::default());
    let key = AccountKey::new(Provider::Lichess, "Alice");
    vault
        .tokens
        .lock()
        .unwrap()
        .insert(key, AccessToken::new("secret"));
    let loopback = Arc::new(FakeLoopback::new());
    let flow = AccountFlow::new(client.clone(), vault, loopback.clone());

    let pending = flow.start_lichess_sign_in(None, page()).unwrap();
    let state = query_value(pending.auth_url(), "state").unwrap();
    loopback.state.lock().unwrap().params = Some(Ok(CallbackParams {
        code: "code".to_owned(),
        state,
    }));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::Request(RequestError::NotAllowed))
    );
    for provider in [Provider::Lichess, Provider::ChessCom] {
        assert_eq!(
            flow.look_up(provider, "Alice", &Cancel::new()).await,
            Err(AccountError::Request(RequestError::NotAllowed))
        );
    }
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
                filter: GameFilter::default(),
            },
        )
        .await,
        Err(AccountError::Request(RequestError::NotAllowed))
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
                filter: GameFilter::default(),
            },
        )
        .await,
        Err(AccountError::Request(RequestError::NotAllowed))
    );
    assert_eq!(
        flow.sign_out(&session, &Cancel::new()).await,
        Err(AccountError::Request(RequestError::NotAllowed))
    );
    assert_eq!(flow.sign_out(&chess, &Cancel::new()).await, Ok(()));

    assert_eq!(
        client
            .fetch_profile(
                profile_request(Provider::Lichess, "https://lichess.org/api/account"),
                Cancel::new()
            )
            .await,
        Err(AccountError::Request(RequestError::NotAllowed))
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
        Err(AccountError::Request(RequestError::NotAllowed))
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
        Err(AccountError::Request(RequestError::NotAllowed))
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
        Err(AccountError::Request(RequestError::NotAllowed))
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
        Err(AccountError::Request(RequestError::NotAllowed))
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
        Err(AccountError::Request(RequestError::NotAllowed))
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
    assert_eq!(
        requests[0].header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    let body = requests[0].body_text();
    assert!(body.contains("grant_type=authorization_code"));
    assert!(body.contains("code=auth+code"));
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
        "/pub/player/alice/games/2024/01" => Reply::ok(
            br#"{"games":[{"url":"https://www.chess.com/game/live/42","pgn":"1. e4","end_time":10}]}"#,
        ),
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
            end_time: Some(10),
            game_id: Some("42".to_owned()),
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
        Err(AccountError::Request(RequestError::Malformed))
    );
    assert_eq!(server.requests().len(), 3);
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

fn valid_request(state: &str) -> CallbackRequest {
    CallbackRequest {
        expected_state: state.to_owned(),
        page: page(),
    }
}

#[tokio::test]
async fn loopback_handles_a_speculative_connection_while_the_callback_arrives() {
    let default_server = LoopbackServer::default();
    assert!(format!("{default_server:?}").contains("LoopbackServer"));
    let callback = LoopbackServer::new().bind().unwrap();
    let redirect = callback.redirect_uri().to_owned();
    let address = address_of(&redirect);
    let task = tokio::spawn(async move {
        callback
            .wait(valid_request("state-value"), Cancel::new())
            .await
    });
    let speculative = TcpStream::connect(address).await.unwrap();
    let valid = send_raw(
        address,
        b"GET /callback?code=auth-code&state=state-value HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(valid.starts_with("HTTP/1.1 200 OK"));
    assert!(valid.contains("You can close this window."));
    let params = timed(task).await.unwrap().unwrap();
    assert_eq!(
        params,
        CallbackParams {
            code: "auth-code".to_owned(),
            state: "state-value".to_owned(),
        }
    );
    drop(speculative);
}

#[tokio::test]
async fn loopback_ignores_wrong_state_broken_and_oversized_requests() {
    let callback = LoopbackServer::new().bind().unwrap();
    let redirect = callback.redirect_uri().to_owned();
    let address = address_of(&redirect);
    let task = tokio::spawn(async move {
        callback
            .wait(valid_request("expected"), Cancel::new())
            .await
    });
    let wrong = send_raw(
        address,
        b"GET /callback?code=code&state=wrong HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(wrong.starts_with("HTTP/1.1 400 Bad Request"));
    let missing = send_raw(address, b"GET /callback?code=a HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(missing.starts_with("HTTP/1.1 400 Bad Request"));
    let bad_method = send_raw(
        address,
        b"POST /callback?code=a&state=expected HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(bad_method.starts_with("HTTP/1.1 400 Bad Request"));
    let wrong_path = send_raw(
        address,
        b"GET /wrong?code=a&state=expected HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(wrong_path.starts_with("HTTP/1.1 400 Bad Request"));
    let wrong_error = send_raw(
        address,
        b"GET /callback?error=access_denied&state=wrong HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(wrong_error.starts_with("HTTP/1.1 400 Bad Request"));
    let huge = vec![b'a'; 17 * 1024];
    let response = send_raw(address, &huge).await;
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    let mut padded = b"GET /callback?code=bad&state=expected HTTP/1.1\r\nX-Pad: ".to_vec();
    padded.extend_from_slice(&vec![b'a'; 17 * 1024]);
    padded.extend_from_slice(b"\r\n\r\n");
    let response = send_raw(address, &padded).await;
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    let valid = send_raw(
        address,
        b"GET /callback?code=good&state=expected HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(valid.starts_with("HTTP/1.1 200 OK"));
    let params = timed(task).await.unwrap().unwrap();
    assert_eq!(params.code, "good");
    assert_eq!(params.state, "expected");
}

#[tokio::test]
async fn loopback_maps_denied_and_times_out_whole_sign_in() {
    let callback = LoopbackServer::new().bind().unwrap();
    let address = address_of(callback.redirect_uri());
    let task = tokio::spawn(async move {
        callback
            .wait(valid_request("expected"), Cancel::new())
            .await
    });
    let denied = send_raw(
        address,
        b"GET /callback?error=access_denied&state=expected HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(denied.starts_with("HTTP/1.1 200 OK"));
    assert!(denied.contains("Sign-in failed."));
    assert_eq!(timed(task).await.unwrap(), Err(AccountError::Denied));

    let callback = LoopbackServer::with_timeouts(Duration::from_secs(1), Duration::ZERO)
        .bind()
        .unwrap();
    assert_eq!(
        timed(callback.wait(valid_request("expected"), Cancel::new())).await,
        Err(AccountError::Request(RequestError::TimedOut))
    );

    let callback = LoopbackServer::new().bind().unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        timed(callback.wait(valid_request("expected"), cancel)).await,
        Err(AccountError::Request(RequestError::Cancelled))
    );
}

#[test]
fn callback_parser_reads_code_state_and_error_queries() {
    assert_eq!(parse_callback(b""), None);
    assert_eq!(
        parse_callback(b"GET /callback?code=a&state=b HTTP/1.1\r\n\r\n"),
        Some(CallbackQuery::Code {
            code: "a".to_owned(),
            state: "b".to_owned(),
        })
    );
    assert_eq!(
        parse_callback(b"GET /callback?error=access_denied&state=b HTTP/1.1\r\n\r\n"),
        Some(CallbackQuery::Error {
            error: "access_denied".to_owned(),
            state: "b".to_owned(),
        })
    );
    assert_eq!(
        parse_callback(b"GET /callback?code=&state=b HTTP/1.1\r\n\r\n"),
        None
    );
    assert_eq!(
        parse_callback(b"GET /callback?code=a HTTP/1.1\r\n\r\n"),
        None
    );
    assert_eq!(
        parse_callback(b"GET /callback?code=a&state= HTTP/1.1\r\n\r\n"),
        None
    );
    assert_eq!(
        parse_callback(b"GET /callback?error=&state=b HTTP/1.1\r\n\r\n"),
        None
    );
    assert_eq!(parse_callback(&[0xff, 0xfe]), None);
}

/// All tests share one store in memory.
fn use_mock_keys() {
    static STORE: std::sync::Once = std::sync::Once::new();
    STORE.call_once(|| {
        keyring_core::set_default_store(keyring_core::mock::Store::new().unwrap());
    });
}

fn mock_entry(service: &str, user: &str) -> keyring::Entry {
    keyring::Entry {
        inner: keyring_core::Entry::new(service, user).unwrap(),
    }
}

#[tokio::test]
async fn keyring_helpers_and_async_vault_cover_success_and_degradation() {
    use_mock_keys();
    let entry = mock_entry("service", "lichess:alice");
    let token = AccessToken::new("secret-token");
    assert_eq!(store_token(Ok(entry), &token), TokenStorage::Persisted);
    let loaded = load_token(Ok(mock_entry("service", "lichess:alice")))
        .unwrap()
        .unwrap();
    assert_eq!(loaded.secret(), "secret-token");
    delete_token(Ok(mock_entry("service", "lichess:alice"))).unwrap();
    assert_eq!(
        load_token(Ok(mock_entry("service", "lichess:alice"))),
        Ok(None)
    );
    delete_token(Ok(mock_entry("service", "lichess:alice"))).unwrap();
    let broken = keyring::Error::Invalid("test".to_owned(), "broken".to_owned());
    let entry_error = || keyring::Error::Invalid("test".to_owned(), "broken".to_owned());
    assert_eq!(
        store_token(Err(entry_error()), &token),
        TokenStorage::SessionOnly
    );
    assert_eq!(load_token(Err(entry_error())), Err(AccountError::KeyStore));
    assert_eq!(
        delete_token(Err(entry_error())),
        Err(AccountError::KeyStore)
    );
    let failing = mock_entry("service", "failing");
    let credential = failing
        .inner
        .as_any()
        .downcast_ref::<keyring_core::mock::Cred>()
        .unwrap();
    credential.set_error(keyring::Error::NoEntry);
    assert_eq!(store_token(Ok(failing), &token), TokenStorage::SessionOnly);
    let failing_load = mock_entry("service", "failing-load");
    let credential = failing_load
        .inner
        .as_any()
        .downcast_ref::<keyring_core::mock::Cred>()
        .unwrap();
    credential.set_error(broken);
    assert_eq!(load_token(Ok(failing_load)), Err(AccountError::KeyStore));
    let failing_delete = mock_entry("service", "failing-delete");
    let credential = failing_delete
        .inner
        .as_any()
        .downcast_ref::<keyring_core::mock::Cred>()
        .unwrap();
    credential.set_error(keyring::Error::NoEntry);
    assert_eq!(
        store_token(Ok(failing_delete), &token),
        TokenStorage::SessionOnly
    );
    let delete_error = mock_entry("service", "delete-error");
    let credential = delete_error
        .inner
        .as_any()
        .downcast_ref::<keyring_core::mock::Cred>()
        .unwrap();
    credential.set_error(keyring::Error::Invalid(
        "test".to_owned(),
        "broken".to_owned(),
    ));
    assert_eq!(delete_token(Ok(delete_error)), Err(AccountError::KeyStore));

    let mock_vault =
        KeyringVault::with_entry_factory(|key| Ok(mock_entry("svc", &key.storage_key())));
    let key = AccountKey::new(Provider::Lichess, "MockUser");
    assert_eq!(
        mock_vault.save(key.clone(), token.clone()).await,
        Ok(TokenStorage::Persisted)
    );
    assert_eq!(
        mock_vault
            .load(key.clone())
            .await
            .unwrap()
            .unwrap()
            .secret(),
        "secret-token"
    );
    mock_vault.delete(key.clone()).await.unwrap();
    assert_eq!(mock_vault.load(key.clone()).await, Ok(None));
    mock_vault.delete(key).await.unwrap();

    let broken_vault = KeyringVault::with_entry_factory(|_| {
        Err(keyring::Error::Invalid(
            "test".to_owned(),
            "broken".to_owned(),
        ))
    });
    let key = AccountKey::new(Provider::Lichess, "Broken");
    assert_eq!(
        broken_vault.save(key.clone(), token).await,
        Ok(TokenStorage::SessionOnly)
    );
    assert_eq!(
        broken_vault.load(key.clone()).await,
        Err(AccountError::KeyStore)
    );
    assert_eq!(broken_vault.delete(key).await, Err(AccountError::KeyStore));
}

#[test]
fn a_window_outside_of_the_runtime_signs_in_and_streams_games() {
    use_mock_keys();
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    let runtime = builder.worker_threads(1).enable_all().build().unwrap();
    let handle = runtime.handle().clone();
    // The window has neither sockets nor timers of its own.
    let window = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();

    let callback = LoopbackServer::new()
        .on_runtime(handle.clone())
        .bind()
        .unwrap();
    let address = address_of(callback.redirect_uri());
    let browser = runtime.spawn(async move {
        let raw = "GET /callback?code=c&state=expected HTTP/1.1\r\n\r\n";
        send_raw(address, raw.as_bytes()).await
    });
    let params = window.block_on(callback.wait(valid_request("expected"), Cancel::new()));
    assert_eq!(params.unwrap().code, "c");
    assert!(runtime.block_on(browser).unwrap().contains("200 OK"));

    let vault =
        KeyringVault::with_entry_factory(|key| Ok(mock_entry("window", &key.storage_key())))
            .on_runtime(handle.clone());
    let key = AccountKey::new(Provider::Lichess, "Window");
    let saved = window.block_on(vault.save(key.clone(), AccessToken::new("kept")));
    assert_eq!(saved, Ok(TokenStorage::Persisted));
    let loaded = window.block_on(vault.load(key)).unwrap();
    assert_eq!(loaded.unwrap().secret(), "kept");

    let server = runtime.block_on(TestServer::start(|_, _| Reply::ok("1. e4 *")));
    let http = server.client(NetworkPermission::new(true));
    let client = ConnectAccountClient::new(http.on_runtime(handle));
    let sink = Arc::new(RecordingSink::default());
    let request = LichessGamesRequest {
        url: "https://lichess.org/api/games/user/Alice".to_owned(),
        token: None,
    };
    let streamed = client.stream_lichess_games(request, Cancel::new(), sink.clone());
    window.block_on(streamed).unwrap();
    assert_eq!(sink.writes.lock().unwrap().concat(), b"1. e4 *");
}
