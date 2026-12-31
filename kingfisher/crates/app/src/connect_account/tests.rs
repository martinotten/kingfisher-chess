#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many request details in one place"
)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

use super::*;

fn token(value: &str) -> AccessToken {
    AccessToken::new(value)
}

fn profile(username: &str) -> AccountProfile {
    AccountProfile {
        username: username.to_owned(),
        title: Some("GM".to_owned()),
        ratings: Ratings {
            bullet: Some(3000),
            blitz: Some(2900),
            rapid: Some(2800),
            classical: Some(2700),
            correspondence: Some(2600),
            puzzle: Some(2500),
        },
    }
}

fn page() -> CallbackPage {
    CallbackPage::new(
        "Done - you can close this window.",
        "Failed - close this window.",
    )
}

#[derive(Default)]
struct StreamScript {
    chunks: Vec<Vec<u8>>,
    end: Option<AccountError>,
    started: Option<tokio::sync::oneshot::Sender<()>>,
    wait_forever: bool,
}

struct FakeHttp {
    profiles: Mutex<VecDeque<Result<AccountProfile, AccountError>>>,
    profile_requests: Mutex<Vec<ProfileRequest>>,
    exchanges: Mutex<VecDeque<Result<AccessToken, AccountError>>>,
    exchange_requests: Mutex<Vec<TokenExchangeRequest>>,
    revokes: Mutex<VecDeque<Result<(), AccountError>>>,
    revoke_requests: Mutex<Vec<RevokeRequest>>,
    archives: Mutex<VecDeque<Result<Vec<String>, AccountError>>>,
    archive_requests: Mutex<Vec<ArchivesRequest>>,
    games: Mutex<VecDeque<Result<Vec<DownloadedGame>, AccountError>>>,
    game_requests: Mutex<Vec<ArchiveRequest>>,
    streams: Mutex<VecDeque<StreamScript>>,
    stream_requests: Mutex<Vec<LichessGamesRequest>>,
    cancel_after_archives: Mutex<Option<Cancel>>,
}

impl FakeHttp {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            profiles: Mutex::new(VecDeque::new()),
            profile_requests: Mutex::new(Vec::new()),
            exchanges: Mutex::new(VecDeque::new()),
            exchange_requests: Mutex::new(Vec::new()),
            revokes: Mutex::new(VecDeque::new()),
            revoke_requests: Mutex::new(Vec::new()),
            archives: Mutex::new(VecDeque::new()),
            archive_requests: Mutex::new(Vec::new()),
            games: Mutex::new(VecDeque::new()),
            game_requests: Mutex::new(Vec::new()),
            streams: Mutex::new(VecDeque::new()),
            stream_requests: Mutex::new(Vec::new()),
            cancel_after_archives: Mutex::new(None),
        })
    }

    fn push_profile(&self, result: Result<AccountProfile, AccountError>) {
        self.profiles.lock().unwrap().push_back(result);
    }

    fn push_exchange(&self, result: Result<AccessToken, AccountError>) {
        self.exchanges.lock().unwrap().push_back(result);
    }

    fn push_revoke(&self, result: Result<(), AccountError>) {
        self.revokes.lock().unwrap().push_back(result);
    }

    fn push_stream(&self, chunks: Vec<&str>) {
        self.push_script(StreamScript {
            chunks: chunks
                .into_iter()
                .map(|chunk| chunk.as_bytes().to_vec())
                .collect(),
            ..StreamScript::default()
        });
    }

    fn push_script(&self, script: StreamScript) {
        self.streams.lock().unwrap().push_back(script);
    }
}

impl AccountHttp for FakeHttp {
    fn fetch_profile(
        &self,
        request: ProfileRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<AccountProfile, AccountError>> {
        self.profile_requests.lock().unwrap().push(request);
        let response = self
            .profiles
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(profile("default")));
        Box::pin(async move { response })
    }

    fn exchange_code(
        &self,
        request: TokenExchangeRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<AccessToken, AccountError>> {
        self.exchange_requests.lock().unwrap().push(request);
        let response = self
            .exchanges
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(token("oauth-token")));
        Box::pin(async move { response })
    }

    fn revoke_token(
        &self,
        request: RevokeRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        self.revoke_requests.lock().unwrap().push(request);
        let response = self.revokes.lock().unwrap().pop_front().unwrap_or(Ok(()));
        Box::pin(async move { response })
    }

    fn list_archives(
        &self,
        request: ArchivesRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<String>, AccountError>> {
        self.archive_requests.lock().unwrap().push(request);
        if let Some(cancel) = self.cancel_after_archives.lock().unwrap().take() {
            cancel.cancel();
        }
        let response = self
            .archives
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()));
        Box::pin(async move { response })
    }

    fn fetch_games(
        &self,
        request: ArchiveRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<DownloadedGame>, AccountError>> {
        self.game_requests.lock().unwrap().push(request);
        let response = self
            .games
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()));
        Box::pin(async move { response })
    }

    fn stream_lichess_games(
        &self,
        request: LichessGamesRequest,
        _cancel: Cancel,
        sink: Arc<dyn PgnSink>,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        self.stream_requests.lock().unwrap().push(request);
        let script = self.streams.lock().unwrap().pop_front().unwrap_or_default();
        Box::pin(async move {
            for chunk in script.chunks {
                sink.write(&chunk)?;
            }
            if let Some(started) = script.started
                && started.send(()).is_err()
            {
                return Err(AccountError::Storage);
            }
            if script.wait_forever {
                std::future::pending::<()>().await;
            }
            match script.end {
                Some(error) => Err(error),
                None => Ok(()),
            }
        })
    }
}

struct FakeVault {
    storage: TokenStorage,
    tokens: Mutex<HashMap<AccountKey, AccessToken>>,
    saved: Mutex<Vec<AccountKey>>,
    deleted: Mutex<Vec<AccountKey>>,
    fail: Option<AccountError>,
}

impl FakeVault {
    fn new(storage: TokenStorage) -> Arc<Self> {
        Arc::new(Self {
            storage,
            tokens: Mutex::new(HashMap::new()),
            saved: Mutex::new(Vec::new()),
            deleted: Mutex::new(Vec::new()),
            fail: None,
        })
    }

    fn failing(error: AccountError) -> Arc<Self> {
        Arc::new(Self {
            storage: TokenStorage::Persisted,
            tokens: Mutex::new(HashMap::new()),
            saved: Mutex::new(Vec::new()),
            deleted: Mutex::new(Vec::new()),
            fail: Some(error),
        })
    }

    fn with_token(self: &Arc<Self>, key: AccountKey, token: AccessToken) -> Arc<Self> {
        self.tokens.lock().unwrap().insert(key, token);
        Arc::clone(self)
    }
}

impl TokenVault for FakeVault {
    fn save(
        &self,
        key: AccountKey,
        token: AccessToken,
    ) -> BoxFuture<'static, Result<TokenStorage, AccountError>> {
        self.saved.lock().unwrap().push(key.clone());
        let fail = self.fail.clone();
        let storage = self.storage;
        if storage == TokenStorage::Persisted {
            self.tokens.lock().unwrap().insert(key, token);
        }
        Box::pin(async move {
            if let Some(error) = fail {
                Err(error)
            } else {
                Ok(storage)
            }
        })
    }

    fn load(
        &self,
        key: AccountKey,
    ) -> BoxFuture<'static, Result<Option<AccessToken>, AccountError>> {
        let fail = self.fail.clone();
        let token = self.tokens.lock().unwrap().get(&key).cloned();
        Box::pin(async move {
            if let Some(error) = fail {
                Err(error)
            } else {
                Ok(token)
            }
        })
    }

    fn delete(&self, key: AccountKey) -> BoxFuture<'static, Result<(), AccountError>> {
        self.deleted.lock().unwrap().push(key.clone());
        let fail = self.fail.clone();
        self.tokens.lock().unwrap().remove(&key);
        Box::pin(async move {
            if let Some(error) = fail {
                Err(error)
            } else {
                Ok(())
            }
        })
    }
}

#[derive(Default)]
struct CallbackState {
    binds: usize,
    fail_bind: bool,
    redirect_uri: String,
    params: Option<Result<CallbackParams, AccountError>>,
    requests: Vec<CallbackRequest>,
}

struct FakeLoopback {
    state: Arc<Mutex<CallbackState>>,
}

impl FakeLoopback {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Arc::new(Mutex::new(CallbackState {
                redirect_uri: "http://127.0.0.1:4444/callback".to_owned(),
                ..CallbackState::default()
            })),
        })
    }

    fn set_params(&self, params: Result<CallbackParams, AccountError>) {
        self.state.lock().unwrap().params = Some(params);
    }
}

struct FakeCallback {
    state: Arc<Mutex<CallbackState>>,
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
        let mut state = self.state.lock().unwrap();
        state.binds += 1;
        if state.fail_bind {
            return Err(AccountError::CallbackUnavailable);
        }
        Ok(Box::new(FakeCallback {
            state: Arc::clone(&self.state),
            redirect_uri: state.redirect_uri.clone(),
        }))
    }
}

#[derive(Default)]
struct FakeSink {
    writes: Mutex<Vec<Vec<u8>>>,
    checkpoints: Mutex<Vec<DownloadCursor>>,
    fail_write: bool,
    fail_checkpoint: bool,
    cancel_on_write_at: Option<(usize, Cancel)>,
    cancel_on_checkpoint: Option<Cancel>,
}

impl FakeSink {
    fn text(&self) -> String {
        String::from_utf8(self.writes.lock().unwrap().concat()).unwrap()
    }
}

impl PgnSink for FakeSink {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        if self.fail_write {
            return Err(AccountError::Storage);
        }
        self.writes.lock().unwrap().push(chunk.to_vec());
        if let Some((index, cancel)) = &self.cancel_on_write_at
            && self.writes.lock().unwrap().len() >= *index
        {
            cancel.cancel();
        }
        Ok(())
    }

    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError> {
        if self.fail_checkpoint {
            return Err(AccountError::Storage);
        }
        self.checkpoints.lock().unwrap().push(cursor);
        if let Some(cancel) = &self.cancel_on_checkpoint {
            cancel.cancel();
        }
        Ok(())
    }
}

fn make_flow(
    http: Arc<FakeHttp>,
    vault: Arc<FakeVault>,
    loopback: Arc<FakeLoopback>,
) -> AccountFlow {
    AccountFlow::new(http, vault, loopback)
}

fn query_value(url: &str, name: &str) -> Option<String> {
    let parsed = url::Url::parse(url).unwrap();
    parsed
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

fn cursor(ms: u64, id: &str) -> DownloadCursor {
    DownloadCursor::new(ms).with_game_id(id)
}

fn download_options<'a>(
    since: Option<DownloadCursor>,
    sink: Arc<dyn PgnSink>,
    cancel: &'a Cancel,
) -> DownloadOptions<'a> {
    DownloadOptions {
        since,
        sink,
        cancel,
        filter: GameFilter::default(),
    }
}

const GAME_ONE: &str = "[Event \"Rated game\"]\n[GameId \"game-one\"]\n[UTCDate \"2024.01.02\"]\n[UTCTime \"03:04:05\"]\n\n1. e4 e5 1-0\n\n";
const GAME_TWO: &str = "[Event \"Rated game\"]\n[GameId \"game-two\"]\n[UTCDate \"2024.01.03\"]\n[UTCTime \"00:00:00\"]\n\n1. d4 d5 1/2-1/2\n\n";

#[test]
fn usernames_and_urls_follow_the_api_contract() {
    assert_eq!(validate_username("Alice_b-1.2"), Ok("Alice_b-1.2"));
    assert_eq!(validate_username("a"), Ok("a"));
    assert!(validate_username(&"a".repeat(64)).is_ok());
    for bad in ["", ".", "..", "a/b", "a b", &"a".repeat(65)] {
        assert_eq!(validate_username(bad), Err(AccountError::InvalidUsername));
    }
    assert_eq!(
        lichess_user_url("Alice").unwrap(),
        "https://lichess.org/api/user/Alice"
    );
    assert_eq!(
        chess_com_stats_url("Alice").unwrap(),
        "https://api.chess.com/pub/player/alice/stats"
    );
    assert_eq!(
        chess_com_archives_url("Alice").unwrap(),
        "https://api.chess.com/pub/player/alice/games/archives"
    );
    let default = lichess_games_url("Alice", None, &GameFilter::default()).unwrap();
    assert_eq!(
        default,
        "https://lichess.org/api/games/user/Alice?sort=dateAsc"
    );
    let cursor = DownloadCursor::new(1_700_000_000_123).with_game_id("game-one");
    let since = lichess_games_url("Alice", Some(&cursor), &GameFilter::default()).unwrap();
    assert_eq!(since, format!("{default}&since=1700000000123"));
    assert_eq!(
        lichess_games_url(
            "Alice",
            Some(&DownloadCursor::new(MIN_LICHESS_SINCE_MS - 1)),
            &GameFilter::default(),
        )
        .unwrap(),
        default
    );
    let filtered = lichess_games_url(
        "Alice",
        None,
        &GameFilter {
            rated: Some(true),
            perf_types: Some(vec![PerfType::Blitz, PerfType::Rapid]),
        },
    )
    .unwrap();
    assert!(filtered.contains("rated=true"));
    assert!(filtered.contains("perfType=blitz%2Crapid"));
    let casual = lichess_games_url(
        "Alice",
        None,
        &GameFilter {
            rated: Some(false),
            perf_types: Some(Vec::new()),
        },
    )
    .unwrap();
    assert!(casual.contains("rated=false"));
    assert!(!casual.contains("perfType"));
    assert_eq!(DownloadCursor::new(0).milliseconds(), 0);
    assert_eq!(DownloadCursor::new(0).game_id(), None);
    assert_eq!(cursor.game_id(), Some("game-one"));
    assert_eq!(MIN_LICHESS_SINCE_MS, 1_356_998_400_070);
    assert_eq!(PerfType::UltraBullet.as_str(), "ultraBullet");
    assert_eq!(PerfType::Bullet.as_str(), "bullet");
    assert_eq!(PerfType::Blitz.as_str(), "blitz");
    assert_eq!(PerfType::Rapid.as_str(), "rapid");
    assert_eq!(PerfType::Classical.as_str(), "classical");
    assert_eq!(PerfType::Correspondence.as_str(), "correspondence");
}

#[test]
fn authorization_url_contains_pkce_state_scope_and_optional_username() {
    let url = authorization_url(
        "http://127.0.0.1:4567/callback",
        "state-value",
        "challenge-value",
        Some("Alice"),
    );
    assert!(url.starts_with("https://lichess.org/oauth?"));
    assert_eq!(query_value(&url, "response_type").as_deref(), Some("code"));
    assert_eq!(
        query_value(&url, "client_id").as_deref(),
        Some(LICHESS_CLIENT_ID)
    );
    assert_eq!(
        query_value(&url, "redirect_uri").as_deref(),
        Some("http://127.0.0.1:4567/callback")
    );
    assert_eq!(
        query_value(&url, "scope").as_deref(),
        Some("preference:read")
    );
    assert_eq!(query_value(&url, "state").as_deref(), Some("state-value"));
    assert_eq!(
        query_value(&url, "code_challenge").as_deref(),
        Some("challenge-value")
    );
    assert_eq!(
        query_value(&url, "code_challenge_method").as_deref(),
        Some("S256")
    );
    assert_eq!(query_value(&url, "username").as_deref(), Some("Alice"));
    let without = authorization_url("http://127.0.0.1:1/callback", "s", "c", None);
    assert_eq!(query_value(&without, "username"), None);
}

#[test]
fn archive_months_and_parsing_handle_wire_values() {
    assert_eq!(
        archive_month("https://api.chess.com/pub/player/alice/games/2024/02"),
        Some((2024, 2))
    );
    assert_eq!(
        archive_month("https://api.chess.com/pub/player/a/games/2024/13"),
        None
    );
    assert_eq!(archive_month("not a url"), None);
    assert_eq!(archive_month("https://api.chess.com/x/0/01"), None);
    let lichess = br#"{"username":"Alice","title":"GM","perfs":{"bullet":{"rating":3100},"blitz":{"rating":3000},"rapid":{"rating":2900},"classical":{"rating":2800},"correspondence":{"rating":2700},"puzzle":{"rating":2600}}}"#;
    let parsed = parse_profile(Provider::Lichess, lichess, None).unwrap();
    assert_eq!(parsed.username, "Alice");
    assert_eq!(parsed.ratings.bullet, Some(3100));
    let nullable = parse_profile(
        Provider::Lichess,
        br#"{"username":null,"title":null,"perfs":{"blitz":null}}"#,
        Some("Fallback"),
    )
    .unwrap();
    assert_eq!(nullable.username, "Fallback");
    assert_eq!(nullable.title, None);
    assert_eq!(nullable.ratings, Ratings::default());
    let blank_title =
        parse_profile(Provider::Lichess, br#"{"username":"A","title":""}"#, None).unwrap();
    assert_eq!(blank_title.title, None);
    assert_eq!(
        parse_archives(br#"{"archives":null}"#).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        parse_archives(br#"{"archives":[null]}"#).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        parse_chess_com_games(br#"{"games":null}"#).unwrap(),
        Vec::<DownloadedGame>::new()
    );
    let minimal = parse_profile(Provider::Lichess, br#"{}"#, Some("Bob")).unwrap();
    assert_eq!(minimal.username, "Bob");
    assert_eq!(minimal.title, None);
    assert_eq!(minimal.ratings, Ratings::default());
    assert!(matches!(
        parse_profile(Provider::Lichess, br#"{}"#, None),
        Err(AccountError::InvalidResponse { .. })
    ));
    let chess = parse_profile(
        Provider::ChessCom,
        br#"{"chess_bullet":{"last":{"rating":2100}},"chess_blitz":{"last":null},"chess_daily":null}"#,
        Some("Alice"),
    )
    .unwrap();
    assert_eq!(chess.ratings.bullet, Some(2100));
    assert_eq!(chess.ratings.blitz, None);
    assert_eq!(chess.ratings.correspondence, None);
    assert!(matches!(
        parse_profile(Provider::ChessCom, br#"{}"#, None),
        Err(AccountError::InvalidResponse { .. })
    ));
    assert_eq!(
        parse_access_token(br#"{"access_token":"t"}"#).unwrap(),
        token("t")
    );
    for bad in [br#"{}"#.as_slice(), br#"{"access_token":""}"#, b"bad"] {
        assert!(matches!(
            parse_access_token(bad),
            Err(AccountError::InvalidResponse { .. })
        ));
    }
    let archive = "https://api.chess.com/pub/player/alice/games/2024/01";
    assert_eq!(
        parse_archives(format!(r#"{{"archives":["{archive}"]}}"#).as_bytes()).unwrap(),
        vec![archive.to_owned()]
    );
    for bad in [
        br#"{"archives":["http://api.chess.com/pub/player/a/games/2024/01"]}"#.as_slice(),
        br#"{"archives":["https://example.test/x"]}"#,
        br#"{"archives":["https://api.chess.com/wrong"]}"#,
        b"bad",
    ] {
        assert!(matches!(
            parse_archives(bad),
            Err(AccountError::InvalidResponse { .. })
        ));
    }
    let games = parse_chess_com_games(
        br#"{"games":[
        {"url":"https://www.chess.com/game/live/10","pgn":"one","end_time":10},
        {"pgn":null,"end_time":11},
        {"pgn":"two","end_time":12},
        {"pgn":"three"}
    ]}"#,
    )
    .unwrap();
    assert_eq!(games[0].game_id.as_deref(), Some("10"));
    assert_eq!(games[0].end_time, Some(10));
    assert_eq!(games[1].game_id, None);
    assert_eq!(games[1].end_time, Some(12));
    assert_eq!(games[2].pgn, "three");
    assert_eq!(games[2].end_time, None);
}

#[test]
fn secrets_are_redacted_from_debug_output() {
    let secret = "very-secret-token";
    assert_eq!(format!("{:?}", token(secret)), "AccessToken(<redacted>)");
    let exchange = TokenExchangeRequest {
        url: "https://lichess.org/api/token".to_owned(),
        client_id: "id".to_owned(),
        code: "auth-code".to_owned(),
        redirect_uri: "http://127.0.0.1:1/callback".to_owned(),
        code_verifier: "verifier-secret".to_owned(),
    };
    let debug = format!("{exchange:?}");
    assert!(!debug.contains("auth-code"));
    assert!(!debug.contains("verifier-secret"));
    assert!(debug.contains("<redacted>"));
    let callback = CallbackParams {
        code: "auth-code".to_owned(),
        state: "state".to_owned(),
    };
    let callback_debug = format!("{callback:?}");
    assert!(!callback_debug.contains("auth-code"));
    assert!(callback_debug.contains("<redacted>"));
    assert!(callback_debug.contains("state"));
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        Some(token(secret)),
        TokenStorage::Persisted,
    );
    let debug = format!("{session:?}");
    assert!(!debug.contains(secret));
    assert_eq!(session.provider(), Provider::Lichess);
    assert_eq!(session.profile(), &profile("Alice"));
    assert_eq!(session.token_storage(), TokenStorage::Persisted);
    assert_eq!(session.token().map(AccessToken::secret), Some(secret));
    assert_eq!(Provider::Lichess.as_str(), "lichess");
    assert_eq!(Provider::ChessCom.as_str(), "chesscom");
    assert_eq!(
        AccountKey::new(Provider::ChessCom, "A").storage_key(),
        "chesscom:A"
    );
}

#[test]
fn challenge_for_hashes_the_verifier_and_state_matches_constant_time() {
    assert_eq!(
        start_sign_in::challenge_for("test-verifier"),
        "JBbiqONGWPaAmwXk_8bT6UnlPfrn65D32eZlJS-zGG0"
    );
    assert!(start_sign_in::state_matches("same", "same"));
    assert!(!start_sign_in::state_matches("same", "diff"));
    assert!(!start_sign_in::state_matches("aa", "bb"));
    assert!(!start_sign_in::state_matches("short", "longer"));
    assert!(start_sign_in::state_matches("", ""));
}

/// Signs in through the browser; the user allows it at once.
async fn sign_in(
    http: &Arc<FakeHttp>,
    vault: &Arc<FakeVault>,
) -> Result<AccountSession, AccountError> {
    let loopback = FakeLoopback::new();
    let flow = make_flow(http.clone(), vault.clone(), loopback.clone());
    let pending = flow.start_lichess_sign_in(None, page())?;
    let state = query_value(pending.auth_url(), "state").unwrap();
    loopback.set_params(Ok(CallbackParams {
        code: "code".to_owned(),
        state,
    }));
    pending.complete(&Cancel::new()).await
}

#[tokio::test]
async fn a_sign_in_loads_the_profile_and_keeps_the_token() {
    let http = FakeHttp::new();
    http.push_profile(Ok(profile("Alice")));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let session = sign_in(&http, &vault).await.unwrap();
    assert_eq!(session.key(), AccountKey::new(Provider::Lichess, "Alice"));
    assert_eq!(session.token_storage(), TokenStorage::Persisted);
    {
        let requests = http.profile_requests.lock().unwrap();
        assert_eq!(requests[0].url, LICHESS_ACCOUNT_URL);
        let sent = requests[0].token.as_ref().map(AccessToken::secret);
        assert_eq!(sent, Some("oauth-token"));
    }
    assert_eq!(
        vault.saved.lock().unwrap().as_slice(),
        &[AccountKey::new(Provider::Lichess, "Alice")]
    );
    let forgetful = FakeVault::new(TokenStorage::SessionOnly);
    let session = sign_in(&http, &forgetful).await.unwrap();
    assert_eq!(session.token_storage(), TokenStorage::SessionOnly);
    let kept = session.token().map(AccessToken::secret);
    assert_eq!(kept, Some("oauth-token"));
}

#[tokio::test]
async fn a_failed_sign_in_keeps_nothing() {
    let http = FakeHttp::new();
    let vault = FakeVault::new(TokenStorage::Persisted);
    http.push_exchange(Ok(token("")));
    let empty = sign_in(&http, &vault).await;
    assert_eq!(empty, Err(AccountError::InvalidToken));
    assert!(http.profile_requests.lock().unwrap().is_empty());
    http.push_profile(Err(AccountError::Request(RequestError::Offline)));
    http.push_profile(Err(AccountError::Request(RequestError::Status(401))));
    let offline = sign_in(&http, &vault).await;
    assert_eq!(offline, Err(RequestError::Offline.into()));
    let refused = sign_in(&http, &vault).await;
    assert_eq!(refused, Err(AccountError::SignedOut));
    assert!(vault.saved.lock().unwrap().is_empty());
    let failing = FakeVault::failing(AccountError::Storage);
    let unsaved = sign_in(&http, &failing).await;
    assert_eq!(unsaved, Err(AccountError::Storage));
}

#[tokio::test]
async fn pending_sign_in_passes_state_and_page_and_exchanges_code() {
    let http = FakeHttp::new();
    http.push_exchange(Ok(token("oauth-secret")));
    http.push_profile(Ok(profile("Alice")));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let loopback = FakeLoopback::new();
    let flow = make_flow(http.clone(), vault.clone(), loopback.clone());
    let pending = flow.start_lichess_sign_in(Some("Alice"), page()).unwrap();
    let auth_url = pending.auth_url().to_owned();
    assert_eq!(pending.redirect_uri(), "http://127.0.0.1:4444/callback");
    assert!(format!("{pending:?}").contains("PendingSignIn"));
    let state = query_value(&auth_url, "state").unwrap();
    assert_eq!(state.len(), 22);
    let challenge = query_value(&auth_url, "code_challenge").unwrap();
    assert_eq!(
        query_value(&auth_url, "code_challenge_method").as_deref(),
        Some("S256")
    );
    loopback.set_params(Ok(CallbackParams {
        code: "auth-code".to_owned(),
        state: state.clone(),
    }));
    let session = pending.complete(&Cancel::new()).await.unwrap();
    assert_eq!(session.profile().username, "Alice");
    {
        let exchanges = http.exchange_requests.lock().unwrap();
        assert_eq!(exchanges.len(), 1);
        assert_eq!(exchanges[0].url, LICHESS_TOKEN_URL);
        assert_eq!(exchanges[0].code, "auth-code");
        assert_eq!(
            start_sign_in::challenge_for(&exchanges[0].code_verifier),
            challenge
        );
        assert_eq!(exchanges[0].code_verifier.len(), 43);
        assert_eq!(exchanges[0].redirect_uri, "http://127.0.0.1:4444/callback");
    }
    {
        let requests = loopback.state.lock().unwrap();
        assert_eq!(requests.requests.len(), 1);
        assert_eq!(requests.requests[0].expected_state, state);
        assert_eq!(requests.requests[0].page, page());
    }
}

#[tokio::test]
async fn pending_sign_in_reports_denial_mismatch_cancel_and_callback_failures() {
    let http = FakeHttp::new();
    let vault = FakeVault::new(TokenStorage::Persisted);
    let loopback = FakeLoopback::new();
    let flow = make_flow(http.clone(), vault, loopback.clone());

    let pending = flow.start_lichess_sign_in(None, page()).unwrap();
    loopback.set_params(Err(AccountError::Denied));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::Denied)
    );

    let pending = flow.start_lichess_sign_in(None, page()).unwrap();
    assert_eq!(query_value(pending.auth_url(), "username"), None);
    loopback.set_params(Ok(CallbackParams {
        code: "code".to_owned(),
        state: "wrong".to_owned(),
    }));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::OAuthStateMismatch)
    );
    assert!(http.exchange_requests.lock().unwrap().is_empty());

    let pending = flow.start_lichess_sign_in(None, page()).unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        pending.complete(&cancel).await,
        Err(AccountError::Request(RequestError::Cancelled))
    );

    http.push_exchange(Err(AccountError::Request(RequestError::Status(401))));
    let pending = flow.start_lichess_sign_in(None, page()).unwrap();
    loopback.set_params(Ok(CallbackParams {
        code: "code".to_owned(),
        state: query_value(pending.auth_url(), "state").unwrap(),
    }));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::SignedOut)
    );

    let pending = flow.start_lichess_sign_in(None, page()).unwrap();
    loopback.set_params(Err(AccountError::CallbackUnavailable));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::CallbackUnavailable)
    );
    assert_eq!(
        flow.start_lichess_sign_in(Some("bad name"), page())
            .unwrap_err(),
        AccountError::InvalidUsername
    );
    loopback.state.lock().unwrap().fail_bind = true;
    assert_eq!(
        flow.start_lichess_sign_in(None, page()).unwrap_err(),
        AccountError::CallbackUnavailable
    );
}

#[tokio::test]
async fn players_are_found_by_name_on_both_servers() {
    let http = FakeHttp::new();
    let vault = FakeVault::new(TokenStorage::Persisted);
    let flow = make_flow(http.clone(), vault.clone(), FakeLoopback::new());
    let addresses = [
        (Provider::Lichess, "https://lichess.org/api/user/Alice"),
        (
            Provider::ChessCom,
            "https://api.chess.com/pub/player/alice/stats",
        ),
    ];
    for (provider, url) in addresses {
        http.push_profile(Ok(profile("Alice")));
        let session = flow.look_up(provider, "Alice", &Cancel::new()).await;
        let public = AccountSession::public(provider, profile("Alice"));
        assert_eq!(session, Ok(public));
        let request = http.profile_requests.lock().unwrap().pop().unwrap();
        assert_eq!((request.provider, request.url.as_str()), (provider, url));
        assert_eq!(request.username.as_deref(), Some("Alice"));
        assert!(request.token.is_none());
        let invalid = flow.look_up(provider, "a b", &Cancel::new()).await;
        assert_eq!(invalid, Err(AccountError::InvalidUsername));
    }
    assert!(vault.saved.lock().unwrap().is_empty());
    let failures = [
        (RequestError::Status(404), AccountError::UnknownPlayer),
        (RequestError::Status(500), RequestError::Status(500).into()),
        (RequestError::Offline, RequestError::Offline.into()),
    ];
    for (failure, reported) in failures {
        http.push_profile(Err(failure.into()));
        let result = flow
            .look_up(Provider::Lichess, "Alice", &Cancel::new())
            .await;
        assert_eq!(result, Err(reported));
    }
}

#[tokio::test]
async fn a_stored_token_is_read_without_asking_the_server() {
    let key = |name: &str| AccountKey::new(Provider::Lichess, name);
    let http = FakeHttp::new();
    let vault = FakeVault::new(TokenStorage::Persisted)
        .with_token(key("Empty"), token(""))
        .with_token(key("Alice"), token("tok"));
    let flow = make_flow(http.clone(), vault, FakeLoopback::new());
    assert_eq!(
        flow.stored_token(key("Alice")).await,
        Ok(Some(token("tok")))
    );
    assert_eq!(flow.stored_token(key("Empty")).await, Ok(None));
    assert_eq!(flow.stored_token(key("Nobody")).await, Ok(None));
    assert!(http.profile_requests.lock().unwrap().is_empty());
    let failing = FakeVault::failing(AccountError::KeyStore);
    let flow = make_flow(http, failing, FakeLoopback::new());
    let failed = flow.stored_token(key("Alice")).await;
    assert_eq!(failed, Err(AccountError::KeyStore));
}

#[tokio::test]
async fn sign_out_revokes_tokens_maps_401_and_deletes_locally() {
    let http = FakeHttp::new();
    let vault = FakeVault::new(TokenStorage::Persisted);
    let flow = make_flow(http.clone(), vault.clone(), FakeLoopback::new());
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        Some(token("session-secret")),
        TokenStorage::SessionOnly,
    );
    flow.sign_out(&session, &Cancel::new()).await.unwrap();
    {
        let revokes = http.revoke_requests.lock().unwrap();
        assert_eq!(revokes.len(), 1);
        assert_eq!(revokes[0].url, LICHESS_TOKEN_URL);
        assert_eq!(revokes[0].token.secret(), "session-secret");
    }
    assert_eq!(
        vault.deleted.lock().unwrap().as_slice(),
        &[AccountKey::new(Provider::Lichess, "Alice")]
    );

    let key = AccountKey::new(Provider::Lichess, "Bob");
    let vault =
        FakeVault::new(TokenStorage::Persisted).with_token(key.clone(), token("vault-secret"));
    let flow = make_flow(http.clone(), vault.clone(), FakeLoopback::new());
    let no_token = AccountSession::new(
        Provider::Lichess,
        profile("Bob"),
        None,
        TokenStorage::Persisted,
    );
    flow.sign_out(&no_token, &Cancel::new()).await.unwrap();
    assert_eq!(
        http.revoke_requests.lock().unwrap()[1].token.secret(),
        "vault-secret"
    );
    assert_eq!(vault.deleted.lock().unwrap().as_slice(), &[key]);

    let empty = AccountSession::new(
        Provider::Lichess,
        profile("Carol"),
        Some(token("")),
        TokenStorage::Persisted,
    );
    let count = http.revoke_requests.lock().unwrap().len();
    flow.sign_out(&empty, &Cancel::new()).await.unwrap();
    assert_eq!(http.revoke_requests.lock().unwrap().len(), count);

    let chess = AccountSession::new(
        Provider::ChessCom,
        profile("A"),
        None,
        TokenStorage::NotApplicable,
    );
    flow.sign_out(&chess, &Cancel::new()).await.unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        flow.sign_out(&empty, &cancel).await,
        Err(AccountError::Request(RequestError::Cancelled))
    );

    http.push_revoke(Err(AccountError::Request(RequestError::Status(401))));
    let key = AccountKey::new(Provider::Lichess, "Revoked");
    let vault = FakeVault::new(TokenStorage::Persisted).with_token(key.clone(), token("secret"));
    let flow = make_flow(http.clone(), vault.clone(), FakeLoopback::new());
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Revoked"),
        None,
        TokenStorage::Persisted,
    );
    flow.sign_out(&session, &Cancel::new()).await.unwrap();
    assert_eq!(vault.deleted.lock().unwrap().as_slice(), &[key]);

    http.push_revoke(Err(AccountError::Request(RequestError::Status(500))));
    let failing = make_flow(
        http,
        FakeVault::failing(AccountError::Storage),
        FakeLoopback::new(),
    );
    let with_token = AccountSession::new(
        Provider::Lichess,
        profile("Revoked"),
        Some(token("secret")),
        TokenStorage::Persisted,
    );
    assert_eq!(
        failing.sign_out(&with_token, &Cancel::new()).await,
        Err(AccountError::Storage)
    );
    let failing_vault = make_flow(
        FakeHttp::new(),
        FakeVault::failing(AccountError::Storage),
        FakeLoopback::new(),
    );
    assert_eq!(
        failing_vault.sign_out(&session, &Cancel::new()).await,
        Err(AccountError::Storage)
    );
}

#[tokio::test]
async fn lichess_download_buffers_complete_games_and_skips_the_cursor_game() {
    let http = FakeHttp::new();
    let first = format!("{GAME_ONE}[Ev");
    let second = GAME_TWO[3..].to_owned();
    let stream = format!("{first}{second}");
    let split = first.len();
    http.push_stream(vec![&stream[..split], &stream[split..]]);
    let flow = make_flow(
        http.clone(),
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        Some(token("secret")),
        TokenStorage::Persisted,
    );
    let sink = Arc::new(FakeSink::default());
    let resume = cursor(1_704_164_645_000, "game-one");
    let report = flow
        .download_games(
            &session,
            DownloadOptions {
                since: Some(resume),
                sink: sink.clone(),
                cancel: &Cancel::new(),
                filter: GameFilter {
                    rated: Some(true),
                    perf_types: Some(vec![PerfType::Blitz]),
                },
            },
        )
        .await
        .unwrap();
    assert_eq!(report.games, 1);
    assert_eq!(report.bytes, GAME_TWO.len() as u64);
    assert_eq!(sink.text(), GAME_TWO);
    assert_eq!(
        report.last_game_at,
        Some(cursor(1_704_240_000_000, "game-two"))
    );
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![cursor(1_704_240_000_000, "game-two")]
    );
    let requests = http.stream_requests.lock().unwrap();
    assert_eq!(
        requests[0].url,
        "https://lichess.org/api/games/user/Alice?sort=dateAsc&since=1704164645000&rated=true&perfType=blitz"
    );
    assert_eq!(
        requests[0].token.as_ref().map(AccessToken::secret),
        Some("secret")
    );
}

#[tokio::test]
async fn lichess_download_writes_equal_time_games_after_the_cursor_id() {
    let http = FakeHttp::new();
    let first = GAME_ONE.to_owned();
    let equal = "[Event \"Next\"]\n[GameId \"game-equal\"]\n[UTCDate \"2024.01.02\"]\n[UTCTime \"03:04:05\"]\n\n1. c4 c5 *\n\n";
    http.push_stream(vec![&format!("{first}{equal}")]);
    let flow = make_flow(
        http,
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        None,
        TokenStorage::Persisted,
    );
    let sink = Arc::new(FakeSink::default());
    let report = flow
        .download_games(
            &session,
            download_options(
                Some(cursor(1_704_164_645_000, "game-one")),
                sink.clone(),
                &Cancel::new(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(report.games, 1);
    assert_eq!(sink.text(), equal);
    assert_eq!(
        report.last_game_at,
        Some(cursor(1_704_164_645_000, "game-equal"))
    );
}

#[tokio::test]
async fn lichess_download_never_writes_a_partial_game_on_stream_failure() {
    let http = FakeHttp::new();
    let partial = format!(
        "{GAME_ONE}[Event \"Cut\"]\n[GameId \"cut\"]\n[UTCDate \"2024.01.04\"]\n[UTCTime \"00:00:00\"]\n\n1. e4"
    );
    http.push_script(StreamScript {
        chunks: vec![partial.into_bytes()],
        end: Some(AccountError::Request(RequestError::Cancelled)),
        ..StreamScript::default()
    });
    let flow = make_flow(
        http,
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        None,
        TokenStorage::Persisted,
    );
    let sink = Arc::new(FakeSink::default());
    let error = flow
        .download_games(
            &session,
            download_options(None, sink.clone(), &Cancel::new()),
        )
        .await
        .unwrap_err();
    assert_eq!(error, AccountError::Request(RequestError::Cancelled));
    assert_eq!(sink.text(), GAME_ONE);
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![cursor(1_704_164_645_000, "game-one")]
    );
}

#[tokio::test]
async fn dropping_a_download_future_keeps_completed_games_and_no_partial_one() {
    let http = FakeHttp::new();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let partial = "[Event \"Cut\"]\n[GameId \"cut\"]\n[UTCDate \"2024.01.04\"]\n";
    http.push_script(StreamScript {
        chunks: vec![format!("{GAME_ONE}{partial}").into_bytes()],
        end: None,
        started: Some(started_tx),
        wait_forever: true,
    });
    let flow = make_flow(
        http,
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        None,
        TokenStorage::Persisted,
    );
    let sink = Arc::new(FakeSink::default());
    let task = tokio::spawn({
        let sink = sink.clone();
        async move {
            let cancel = Cancel::new();
            flow.download_games(
                &session,
                DownloadOptions {
                    since: None,
                    sink,
                    cancel: &cancel,
                    filter: GameFilter::default(),
                },
            )
            .await
        }
    });
    started_rx.await.unwrap();
    task.abort();
    assert!(task.await.is_err());
    assert_eq!(sink.text(), GAME_ONE);
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![cursor(1_704_164_645_000, "game-one")]
    );
}

#[tokio::test]
async fn tracker_rejects_an_oversized_single_game_without_writing_it() {
    let sink = Arc::new(FakeSink::default());
    let tracker = fetch_games::TrackingSink::with_limit(sink.clone(), None, 32);
    let error = tracker.write(GAME_ONE.as_bytes()).unwrap_err();
    assert_eq!(error, AccountError::GameTooLarge);
    assert!(sink.writes.lock().unwrap().is_empty());
    assert!(sink.checkpoints.lock().unwrap().is_empty());
    assert!(tracker.finish().is_ok());
}

#[tokio::test]
async fn lichess_download_propagates_errors_and_handles_empty_or_site_tags() {
    let http = FakeHttp::new();
    http.streams
        .lock()
        .unwrap()
        .push_back(StreamScript::default());
    let flow = make_flow(
        http.clone(),
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        Some(token("")),
        TokenStorage::Persisted,
    );
    let sink = Arc::new(FakeSink::default());
    let report = flow
        .download_games(
            &session,
            download_options(Some(DownloadCursor::new(10)), sink.clone(), &Cancel::new()),
        )
        .await
        .unwrap();
    assert_eq!(report.games, 0);
    assert_eq!(report.last_game_at, Some(DownloadCursor::new(10)));
    assert!(http.stream_requests.lock().unwrap()[0].token.is_none());

    let site_game = "[Event \"A\"]\n[Site \"https://lichess.org/game/site-id\"]\n[UTCDate \"2024.01.02\"]\n[UTCTime \"03:04:05\"]\n\n1. e4 *\n\n";
    let no_cursor_game = "[Event \"B\"]\n[UTCDate \"bad\"]\n\n1. d4 *\n\n";
    http.push_stream(vec![site_game, no_cursor_game]);
    let sink = Arc::new(FakeSink::default());
    let report = flow
        .download_games(
            &session,
            download_options(None, sink.clone(), &Cancel::new()),
        )
        .await
        .unwrap();
    assert_eq!(report.games, 2);
    assert_eq!(
        report.last_game_at,
        Some(cursor(1_704_164_645_000, "site-id"))
    );
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![cursor(1_704_164_645_000, "site-id")]
    );

    http.streams.lock().unwrap().push_back(StreamScript {
        chunks: vec![GAME_ONE.as_bytes().to_vec()],
        end: Some(AccountError::Request(RequestError::Offline)),
        ..StreamScript::default()
    });
    assert_eq!(
        flow.download_games(
            &session,
            download_options(None, Arc::new(FakeSink::default()), &Cancel::new())
        )
        .await,
        Err(AccountError::Request(RequestError::Offline))
    );
    let failing = Arc::new(FakeSink {
        fail_write: true,
        ..FakeSink::default()
    });
    http.push_stream(vec![GAME_ONE]);
    assert_eq!(
        flow.download_games(&session, download_options(None, failing, &Cancel::new()))
            .await,
        Err(AccountError::Storage)
    );
    let failing = Arc::new(FakeSink {
        fail_checkpoint: true,
        ..FakeSink::default()
    });
    http.push_stream(vec![GAME_ONE]);
    assert_eq!(
        flow.download_games(&session, download_options(None, failing, &Cancel::new()))
            .await,
        Err(AccountError::Storage)
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        flow.download_games(
            &session,
            download_options(None, Arc::new(FakeSink::default()), &cancel),
        )
        .await,
        Err(AccountError::Request(RequestError::Cancelled))
    );
}

#[tokio::test]
async fn chess_com_download_skips_cursor_game_and_keeps_equal_end_times() {
    let http = FakeHttp::new();
    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2023/12".to_owned(),
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
        "https://api.chess.com/pub/player/alice/games/2024/02".to_owned(),
        "https://api.chess.com/bad/url".to_owned(),
    ]));
    http.games.lock().unwrap().push_back(Ok(vec![
        DownloadedGame {
            pgn: "old".to_owned(),
            end_time: Some(1_705_276_800),
            game_id: Some("old-id".to_owned()),
        },
        DownloadedGame {
            pgn: "cursor".to_owned(),
            end_time: Some(1_705_276_810),
            game_id: Some("cursor-id".to_owned()),
        },
        DownloadedGame {
            pgn: "equal-time".to_owned(),
            end_time: Some(1_705_276_810),
            game_id: Some("equal-id".to_owned()),
        },
    ]));
    http.games
        .lock()
        .unwrap()
        .push_back(Ok(vec![DownloadedGame {
            pgn: "later".to_owned(),
            end_time: Some(1_706_745_600),
            game_id: Some("later-id".to_owned()),
        }]));
    let flow = make_flow(
        http.clone(),
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::ChessCom,
        profile("Alice"),
        None,
        TokenStorage::NotApplicable,
    );
    let sink = Arc::new(FakeSink::default());
    let report = flow
        .download_games(
            &session,
            download_options(
                Some(cursor(1_705_276_810_000, "cursor-id")),
                sink.clone(),
                &Cancel::new(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(report.games, 2);
    assert_eq!(sink.text(), "equal-time\n\nlater\n\n");
    assert_eq!(report.bytes, "equal-time\n\nlater\n\n".len() as u64);
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![
            cursor(1_705_276_810_000, "equal-id"),
            cursor(1_706_745_600_000, "later-id")
        ]
    );
    assert_eq!(
        report.last_game_at,
        Some(cursor(1_706_745_600_000, "later-id"))
    );
    let requests = http.game_requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0].url,
        "https://api.chess.com/pub/player/alice/games/2024/01"
    );
    assert_eq!(
        requests[1].url,
        "https://api.chess.com/pub/player/alice/games/2024/02"
    );
}

#[tokio::test]
async fn chess_com_download_handles_cancellation_errors_and_games_without_cursor() {
    let http = FakeHttp::new();
    let flow = make_flow(
        http.clone(),
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::ChessCom,
        profile("Alice"),
        None,
        TokenStorage::NotApplicable,
    );

    let cancel = Cancel::new();
    *http.cancel_after_archives.lock().unwrap() = Some(cancel.clone());
    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
    ]));
    assert_eq!(
        flow.download_games(
            &session,
            download_options(None, Arc::new(FakeSink::default()), &cancel)
        )
        .await,
        Err(AccountError::Request(RequestError::Cancelled))
    );
    assert!(http.game_requests.lock().unwrap().is_empty());

    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
    ]));
    http.games.lock().unwrap().push_back(Ok(vec![
        DownloadedGame {
            pgn: "one".to_owned(),
            end_time: None,
            game_id: None,
        },
        DownloadedGame {
            pgn: "two".to_owned(),
            end_time: Some(5),
            game_id: Some("two".to_owned()),
        },
    ]));
    let sink = Arc::new(FakeSink::default());
    let report = flow
        .download_games(
            &session,
            download_options(None, sink.clone(), &Cancel::new()),
        )
        .await
        .unwrap();
    assert_eq!(report.games, 2);
    assert_eq!(sink.text(), "one\n\ntwo\n\n");
    assert_eq!(report.last_game_at, Some(cursor(5_000, "two")));

    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
    ]));
    http.games.lock().unwrap().push_back(Ok(vec![
        DownloadedGame {
            pgn: "cancel".to_owned(),
            end_time: Some(10),
            game_id: Some("id".to_owned()),
        },
        DownloadedGame {
            pgn: "never".to_owned(),
            end_time: Some(11),
            game_id: Some("id2".to_owned()),
        },
    ]));
    let cancel = Cancel::new();
    let sink = Arc::new(FakeSink {
        cancel_on_write_at: Some((1, cancel.clone())),
        ..FakeSink::default()
    });
    let error = flow
        .download_games(&session, download_options(None, sink.clone(), &cancel))
        .await
        .unwrap_err();
    assert_eq!(error, AccountError::Request(RequestError::Cancelled));
    assert_eq!(sink.text(), "cancel\n\n");
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![cursor(10_000, "id")]
    );

    http.archives
        .lock()
        .unwrap()
        .push_back(Err(AccountError::Request(RequestError::TooLarge)));
    assert_eq!(
        flow.download_games(
            &session,
            download_options(None, Arc::new(FakeSink::default()), &Cancel::new())
        )
        .await,
        Err(AccountError::Request(RequestError::TooLarge))
    );
    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
    ]));
    http.games
        .lock()
        .unwrap()
        .push_back(Ok(vec![DownloadedGame {
            pgn: "game".to_owned(),
            end_time: Some(1),
            game_id: Some("id".to_owned()),
        }]));
    let failing = Arc::new(FakeSink {
        fail_write: true,
        ..FakeSink::default()
    });
    assert_eq!(
        flow.download_games(&session, download_options(None, failing, &Cancel::new()))
            .await,
        Err(AccountError::Storage)
    );
    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
    ]));
    http.games
        .lock()
        .unwrap()
        .push_back(Ok(vec![DownloadedGame {
            pgn: "game".to_owned(),
            end_time: Some(1),
            game_id: Some("id".to_owned()),
        }]));
    let failing = Arc::new(FakeSink {
        fail_checkpoint: true,
        ..FakeSink::default()
    });
    assert_eq!(
        flow.download_games(&session, download_options(None, failing, &Cancel::new()))
            .await,
        Err(AccountError::Storage)
    );
}

#[tokio::test]
async fn download_rejects_invalid_session_username() {
    let flow = make_flow(
        FakeHttp::new(),
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let session = AccountSession::new(
        Provider::Lichess,
        profile("bad name"),
        None,
        TokenStorage::Persisted,
    );
    assert_eq!(
        flow.download_games(
            &session,
            download_options(None, Arc::new(FakeSink::default()), &Cancel::new()),
        )
        .await,
        Err(AccountError::InvalidUsername)
    );
}

#[test]
fn error_messages_describe_account_failures_without_secrets() {
    let cases = [
        (AccountError::InvalidUsername, "account name"),
        (AccountError::InvalidToken, "token is empty"),
        (AccountError::Request(RequestError::Offline), "reached"),
        (AccountError::SignedOut, "signed out"),
        (AccountError::Denied, "denied"),
        (AccountError::CallbackUnavailable, "callback"),
        (AccountError::OAuthStateMismatch, "match"),
        (AccountError::KeyStore, "key store"),
        (AccountError::Storage, "written"),
        (AccountError::GameTooLarge, "too large"),
        (
            AccountError::InvalidResponse {
                message: "bad".to_owned(),
            },
            "bad",
        ),
    ];
    for (error, needle) in cases {
        let message = error.to_string();
        assert!(message.contains(needle), "{message}");
        assert!(!message.contains("secret"));
    }
    assert_eq!(token("").authorization_header(), None);
    assert_eq!(
        token("secret").authorization_header().as_deref(),
        Some("Bearer secret")
    );
    assert_eq!(
        format!(
            "{:?}",
            make_flow(
                FakeHttp::new(),
                FakeVault::new(TokenStorage::Persisted),
                FakeLoopback::new(),
            )
        ),
        "AccountFlow"
    );
}

impl AccountSession {
    pub(crate) fn token_storage(&self) -> TokenStorage {
        self.storage
    }
}
