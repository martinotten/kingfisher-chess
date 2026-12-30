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

#[derive(Default)]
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
    streams: Mutex<VecDeque<Result<Vec<Vec<u8>>, AccountError>>>,
    stream_requests: Mutex<Vec<LichessGamesRequest>>,
}

impl FakeHttp {
    fn push_profile(&self, result: Result<AccountProfile, AccountError>) {
        self.profiles.lock().unwrap().push_back(result);
    }

    fn push_exchange(&self, result: Result<AccessToken, AccountError>) {
        self.exchanges.lock().unwrap().push_back(result);
    }

    fn push_revoke(&self, result: Result<(), AccountError>) {
        self.revokes.lock().unwrap().push_back(result);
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
        let response = self
            .streams
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()));
        Box::pin(async move {
            let chunks = response?;
            for chunk in chunks {
                sink.write(&chunk)?;
            }
            Ok(())
        })
    }
}

struct FakeVault {
    storage: TokenStorage,
    tokens: Mutex<HashMap<AccountKey, AccessToken>>,
    saved: Mutex<Vec<AccountKey>>,
    deleted: Mutex<Vec<AccountKey>>,
}

impl FakeVault {
    fn new(storage: TokenStorage) -> Arc<Self> {
        Arc::new(Self {
            storage,
            tokens: Mutex::new(HashMap::new()),
            saved: Mutex::new(Vec::new()),
            deleted: Mutex::new(Vec::new()),
        })
    }

    fn with_token(self: &Arc<Self>, key: AccountKey, token: AccessToken) -> Arc<Self> {
        self.tokens.lock().unwrap().insert(key, token);
        Arc::clone(self)
    }
}

impl TokenVault for FakeVault {
    fn save(&self, key: &AccountKey, token: &AccessToken) -> TokenStorage {
        self.saved.lock().unwrap().push(key.clone());
        if self.storage == TokenStorage::Persisted {
            self.tokens
                .lock()
                .unwrap()
                .insert(key.clone(), token.clone());
        }
        self.storage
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
struct CallbackState {
    binds: usize,
    fail_bind: bool,
    redirect_uri: String,
    params: Option<Result<CallbackParams, AccountError>>,
    waits: usize,
    cancel_on_wait: Option<Cancel>,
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
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>> {
        let mut state = self.state.lock().unwrap();
        state.waits += 1;
        if let Some(cancel) = state.cancel_on_wait.take() {
            cancel.cancel();
        }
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
    cancel_on_checkpoint: Option<Cancel>,
    cancel_on_write: Option<Cancel>,
}

impl FakeSink {
    fn text(&self) -> String {
        let writes = self.writes.lock().unwrap();
        String::from_utf8(writes.concat()).unwrap()
    }
}

impl PgnSink for FakeSink {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        self.writes.lock().unwrap().push(chunk.to_vec());
        if self.fail_write {
            return Err(AccountError::Storage);
        }
        if let Some(cancel) = &self.cancel_on_write {
            cancel.cancel();
        }
        Ok(())
    }

    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError> {
        self.checkpoints.lock().unwrap().push(cursor);
        if self.fail_checkpoint {
            return Err(AccountError::Storage);
        }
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

#[test]
fn usernames_are_validated_and_urls_built() {
    assert_eq!(validate_username("Alice_b-1.2"), Ok("Alice_b-1.2"));
    for bad in ["", ".", "..", "a/b", "a b", &"a".repeat(65)] {
        assert_eq!(
            validate_username(bad),
            Err(AccountError::InvalidUsername),
            "{bad}"
        );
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
    let base = lichess_games_url("Alice", None).unwrap();
    assert_eq!(
        base,
        "https://lichess.org/api/games/user/Alice?perfType=ultraBullet,bullet,blitz,rapid,classical,correspondence&rated=true&sort=dateAsc"
    );
    assert_eq!(
        lichess_games_url("Alice", Some(DownloadCursor::new(0))).unwrap(),
        base
    );
    assert_eq!(
        lichess_games_url("Alice", Some(DownloadCursor::new(1700000000))).unwrap(),
        format!("{base}&since=1700000000")
    );
    assert!(lichess_user_url("bad name").is_err());
    assert!(chess_com_stats_url("").is_err());
    assert!(chess_com_archives_url("a/b").is_err());
    assert!(lichess_games_url("..", None).is_err());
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
fn archive_months_parse_from_the_last_two_path_segments() {
    assert_eq!(
        archive_month("https://api.chess.com/pub/player/alice/games/2024/02"),
        Some((2024, 2))
    );
    assert_eq!(
        archive_month("https://api.chess.com/pub/player/alice/games/2024/13"),
        None
    );
    assert_eq!(archive_month("https://api.chess.com/x/0/01"), None);
    assert_eq!(archive_month("https://api.chess.com/x/2024"), None);
    assert_eq!(archive_month("not a url"), None);
    assert_eq!(archive_month("https://api.chess.com/x/2024/aa"), None);
}

#[test]
fn profiles_ratings_tokens_archives_and_games_parse_from_wire_json() {
    let lichess_body = br#"{
        "username": "Alice", "title": "GM",
        "perfs": {
            "bullet": {"rating": 3100}, "blitz": {"rating": 3000},
            "rapid": {"rating": 2900}, "classical": {"rating": 2800},
            "correspondence": {"rating": 2700}, "puzzle": {"rating": 2600}
        }
    }"#;
    let parsed = parse_profile(Provider::Lichess, lichess_body, None).unwrap();
    assert_eq!(parsed.username, "Alice");
    assert_eq!(parsed.title.as_deref(), Some("GM"));
    assert_eq!(
        parsed.ratings,
        Ratings {
            bullet: Some(3100),
            blitz: Some(3000),
            rapid: Some(2900),
            classical: Some(2800),
            correspondence: Some(2700),
            puzzle: Some(2600),
        }
    );
    let minimal = parse_profile(Provider::Lichess, br#"{}"#, Some("Bob")).unwrap();
    assert_eq!(minimal.username, "Bob");
    assert_eq!(minimal.title, None);
    assert_eq!(minimal.ratings, Ratings::default());
    assert!(matches!(
        parse_profile(Provider::Lichess, br#"{}"#, None),
        Err(AccountError::InvalidResponse { .. })
    ));
    assert!(matches!(
        parse_profile(Provider::Lichess, b"not json", None),
        Err(AccountError::InvalidResponse { .. })
    ));
    let chess_body = br#"{
        "chess_bullet": {"last": {"rating": 2100}},
        "chess_blitz": {"last": {"rating": 2000}},
        "chess_rapid": {"last": {"rating": 1900}},
        "chess_daily": {"last": {"rating": 1800}},
        "puzzle": {"last": {"rating": 1700}}
    }"#;
    let chess = parse_profile(Provider::ChessCom, chess_body, Some("Alice")).unwrap();
    assert_eq!(chess.username, "Alice");
    assert_eq!(chess.title, None);
    assert_eq!(chess.ratings.bullet, Some(2100));
    assert_eq!(chess.ratings.blitz, Some(2000));
    assert_eq!(chess.ratings.rapid, Some(1900));
    assert_eq!(chess.ratings.correspondence, Some(1800));
    assert_eq!(chess.ratings.puzzle, Some(1700));
    assert_eq!(chess.ratings.classical, None);
    let sparse = parse_profile(Provider::ChessCom, br#"{}"#, Some("A")).unwrap();
    assert_eq!(sparse.ratings, Ratings::default());
    assert!(matches!(
        parse_profile(Provider::ChessCom, br#"{}"#, None),
        Err(AccountError::InvalidResponse { .. })
    ));

    assert_eq!(
        parse_access_token(br#"{"access_token":"secret-token"}"#).unwrap(),
        token("secret-token")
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
    assert_eq!(parse_archives(br#"{}"#).unwrap(), Vec::<String>::new());
    for bad in [
        br#"{"archives":["http://api.chess.com/pub/player/a/games/2024/01"]}"#.as_slice(),
        br#"{"archives":["https://example.test/x"]}"#,
        br#"{"archives":["not a url"]}"#,
        b"bad",
    ] {
        assert!(matches!(
            parse_archives(bad),
            Err(AccountError::InvalidResponse { .. })
        ));
    }
    let games_body = br#"{"games":[
        {"pgn":"[Event \"a\"]\n*","end_time":10},
        {"pgn":null,"end_time":11},
        {"pgn":"","end_time":12},
        {"end_time":13},
        {"pgn":"[Event \"b\"]\n*"}
    ]}"#;
    assert_eq!(
        parse_chess_com_games(games_body).unwrap(),
        vec![
            DownloadedGame {
                pgn: "[Event \"a\"]\n*".to_owned(),
                end_time: Some(10),
            },
            DownloadedGame {
                pgn: "[Event \"b\"]\n*".to_owned(),
                end_time: None,
            },
        ]
    );
    assert_eq!(
        parse_chess_com_games(br#"{}"#).unwrap(),
        Vec::<DownloadedGame>::new()
    );
    assert!(matches!(
        parse_chess_com_games(b"bad"),
        Err(AccountError::InvalidResponse { .. })
    ));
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
    let exchange_debug = format!("{exchange:?}");
    assert!(!exchange_debug.contains("auth-code"));
    assert!(!exchange_debug.contains("verifier-secret"));
    assert!(exchange_debug.contains("<redacted>"));
    let callback = CallbackParams {
        code: "auth-code".to_owned(),
        state: "state".to_owned(),
    };
    let callback_debug = format!("{callback:?}");
    assert!(!callback_debug.contains("auth-code"));
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        Some(token(secret)),
        TokenStorage::Persisted,
    );
    let session_debug = format!("{session:?}");
    assert!(!session_debug.contains(secret));
    assert!(session_debug.contains("AccessToken(<redacted>)"));
    assert_eq!(session.provider(), Provider::Lichess);
    assert_eq!(session.profile(), &profile("Alice"));
    assert_eq!(session.token_storage(), TokenStorage::Persisted);
    assert_eq!(session.token().map(AccessToken::secret), Some(secret));
}

#[test]
fn challenge_for_hashes_the_verifier_and_state_matches_constant_time() {
    assert_eq!(
        start::challenge_for("test-verifier"),
        "JBbiqONGWPaAmwXk_8bT6UnlPfrn65D32eZlJS-zGG0"
    );
    assert!(start::state_matches("same", "same"));
    assert!(!start::state_matches("same", "diff"));
    assert!(!start::state_matches("short", "longer"));
    assert!(start::state_matches("", ""));
}

#[tokio::test]
async fn sign_in_with_token_fetches_profile_and_reports_storage() {
    let http = Arc::new(FakeHttp::default());
    http.push_profile(Ok(profile("Alice")));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let loopback = FakeLoopback::new();
    let flow = make_flow(http.clone(), vault.clone(), loopback);
    let cancel = Cancel::new();
    let session = flow
        .sign_in_with_token(token("secret-token"), &cancel)
        .await
        .unwrap();
    assert_eq!(session.provider(), Provider::Lichess);
    assert_eq!(session.profile().username, "Alice");
    assert_eq!(session.token_storage(), TokenStorage::Persisted);
    {
        let requests = http.profile_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].provider, Provider::Lichess);
        assert_eq!(requests[0].url, LICHESS_ACCOUNT_URL);
        assert_eq!(
            requests[0].token.as_ref().map(AccessToken::secret),
            Some("secret-token")
        );
    }
    assert_eq!(
        vault.saved.lock().unwrap().as_slice(),
        &[AccountKey::new(Provider::Lichess, "Alice")]
    );

    let session_only = make_flow(
        http.clone(),
        FakeVault::new(TokenStorage::SessionOnly),
        FakeLoopback::new(),
    );
    let session = session_only
        .sign_in_with_token(token("secret-token"), &cancel)
        .await
        .unwrap();
    assert_eq!(session.token_storage(), TokenStorage::SessionOnly);
    assert_eq!(
        session.token().map(AccessToken::secret),
        Some("secret-token")
    );
}

#[tokio::test]
async fn empty_token_and_port_errors_are_reported() {
    let http = Arc::new(FakeHttp::default());
    http.push_profile(Err(AccountError::Offline));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let flow = make_flow(http.clone(), vault.clone(), FakeLoopback::new());
    assert_eq!(
        flow.sign_in_with_token(token(""), &Cancel::new()).await,
        Err(AccountError::InvalidToken)
    );
    assert!(http.profile_requests.lock().unwrap().is_empty());
    assert_eq!(
        flow.sign_in_with_token(token("x"), &Cancel::new()).await,
        Err(AccountError::Offline)
    );
    assert!(vault.saved.lock().unwrap().is_empty());
}

#[tokio::test]
async fn pending_sign_in_builds_pkce_url_exchanges_code_and_signs_in() {
    let http = Arc::new(FakeHttp::default());
    http.push_exchange(Ok(token("oauth-secret")));
    http.push_profile(Ok(profile("Alice")));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let loopback = FakeLoopback::new();
    let flow = make_flow(http.clone(), vault.clone(), loopback.clone());
    let pending = flow.start_lichess_sign_in(Some("Alice")).unwrap();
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
    assert_eq!(query_value(&auth_url, "username").as_deref(), Some("Alice"));
    loopback.set_params(Ok(CallbackParams {
        code: "auth-code".to_owned(),
        state: state.clone(),
    }));
    let session = pending.complete(&Cancel::new()).await.unwrap();
    assert_eq!(session.profile().username, "Alice");
    assert_eq!(session.token_storage(), TokenStorage::Persisted);
    {
        let exchanges = http.exchange_requests.lock().unwrap();
        assert_eq!(exchanges.len(), 1);
        assert_eq!(exchanges[0].url, LICHESS_TOKEN_URL);
        assert_eq!(exchanges[0].code, "auth-code");
        assert_eq!(start::challenge_for(&exchanges[0].code_verifier), challenge);
        assert_eq!(exchanges[0].redirect_uri, "http://127.0.0.1:4444/callback");
        assert_eq!(exchanges[0].client_id, LICHESS_CLIENT_ID);
    }
    {
        let profiles = http.profile_requests.lock().unwrap();
        assert_eq!(
            profiles[0].token.as_ref().map(AccessToken::secret),
            Some("oauth-secret")
        );
    }
}

#[tokio::test]
async fn pending_sign_in_rejects_state_mismatch_and_honours_cancellation() {
    let http = Arc::new(FakeHttp::default());
    let vault = FakeVault::new(TokenStorage::Persisted);
    let loopback = FakeLoopback::new();
    let flow = make_flow(http.clone(), vault, loopback.clone());
    let pending = flow.start_lichess_sign_in(None).unwrap();
    let auth_url = pending.auth_url().to_owned();
    assert_eq!(query_value(&auth_url, "username"), None);
    loopback.set_params(Ok(CallbackParams {
        code: "auth-code".to_owned(),
        state: "wrong-state".to_owned(),
    }));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::OAuthStateMismatch)
    );
    assert!(http.exchange_requests.lock().unwrap().is_empty());

    let pending = flow.start_lichess_sign_in(None).unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        pending.complete(&cancel).await,
        Err(AccountError::Cancelled)
    );
    assert_eq!(loopback.state.lock().unwrap().waits, 1);

    let pending = flow.start_lichess_sign_in(None).unwrap();
    loopback.set_params(Ok(CallbackParams {
        code: "auth-code".to_owned(),
        state: query_value(pending.auth_url(), "state").unwrap(),
    }));
    let cancel = Cancel::new();
    loopback.state.lock().unwrap().cancel_on_wait = Some(cancel.clone());
    assert_eq!(
        pending.complete(&cancel).await,
        Err(AccountError::Cancelled)
    );
    assert!(http.exchange_requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn pending_sign_in_reports_callback_and_exchange_failures() {
    let http = Arc::new(FakeHttp::default());
    http.push_exchange(Err(AccountError::Offline));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let loopback = FakeLoopback::new();
    let flow = make_flow(http, vault, loopback.clone());
    let pending = flow.start_lichess_sign_in(None).unwrap();
    loopback.set_params(Ok(CallbackParams {
        code: "auth-code".to_owned(),
        state: query_value(pending.auth_url(), "state").unwrap(),
    }));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::Offline)
    );

    let pending = flow.start_lichess_sign_in(None).unwrap();
    loopback.set_params(Err(AccountError::CallbackUnavailable));
    assert_eq!(
        pending.complete(&Cancel::new()).await,
        Err(AccountError::CallbackUnavailable)
    );

    assert_eq!(
        flow.start_lichess_sign_in(Some("bad name")).unwrap_err(),
        AccountError::InvalidUsername
    );
    loopback.state.lock().unwrap().fail_bind = true;
    let binds = loopback.state.lock().unwrap().binds;
    assert_eq!(
        flow.start_lichess_sign_in(None).unwrap_err(),
        AccountError::CallbackUnavailable
    );
    assert_eq!(loopback.state.lock().unwrap().binds, binds + 1);
}

#[tokio::test]
async fn chess_com_sign_in_and_load_session_refresh_profiles() {
    let http = Arc::new(FakeHttp::default());
    http.push_profile(Ok(profile("Alice")));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let flow = make_flow(http.clone(), vault.clone(), FakeLoopback::new());
    let session = flow
        .sign_in_chess_com("Alice", &Cancel::new())
        .await
        .unwrap();
    assert_eq!(session.provider(), Provider::ChessCom);
    assert_eq!(session.token_storage(), TokenStorage::NotApplicable);
    assert_eq!(session.token(), None);
    {
        let requests = http.profile_requests.lock().unwrap();
        assert_eq!(requests[0].provider, Provider::ChessCom);
        assert_eq!(
            requests[0].url,
            "https://api.chess.com/pub/player/alice/stats"
        );
        assert_eq!(requests[0].username.as_deref(), Some("Alice"));
        assert!(requests[0].token.is_none());
    }
    assert_eq!(
        flow.sign_in_chess_com("a b", &Cancel::new()).await,
        Err(AccountError::InvalidUsername)
    );

    let key = AccountKey::new(Provider::Lichess, "Alice");
    let vault_with_token = FakeVault::new(TokenStorage::Persisted).with_token(key, token("tok"));
    let flow = make_flow(http.clone(), vault_with_token, FakeLoopback::new());
    http.push_profile(Ok(profile("Alice")));
    let loaded = flow
        .load_session(Provider::Lichess, "Alice", &Cancel::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded.token_storage(), TokenStorage::Persisted);
    assert_eq!(loaded.token().map(AccessToken::secret), Some("tok"));
    assert_eq!(
        flow.load_session(Provider::Lichess, "Nobody", &Cancel::new())
            .await,
        Ok(None)
    );
    http.push_profile(Ok(profile("Alice")));
    let chess = flow
        .load_session(Provider::ChessCom, "Alice", &Cancel::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(chess.provider(), Provider::ChessCom);
    assert_eq!(
        flow.load_session(Provider::ChessCom, "bad name", &Cancel::new())
            .await,
        Err(AccountError::InvalidUsername)
    );
}

#[tokio::test]
async fn sign_out_revokes_stored_and_session_tokens_and_deletes_locally() {
    let http = Arc::new(FakeHttp::default());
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
        profile("Alice"),
        None,
        TokenStorage::NotApplicable,
    );
    flow.sign_out(&chess, &Cancel::new()).await.unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        flow.sign_out(&empty, &cancel).await,
        Err(AccountError::Cancelled)
    );

    http.push_revoke(Err(AccountError::Status { status: 500 }));
    let key = AccountKey::new(Provider::Lichess, "Alice");
    let vault = FakeVault::new(TokenStorage::Persisted).with_token(key.clone(), token("secret"));
    let flow = make_flow(http, vault.clone(), FakeLoopback::new());
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        None,
        TokenStorage::Persisted,
    );
    assert_eq!(
        flow.sign_out(&session, &Cancel::new()).await,
        Err(AccountError::Status { status: 500 })
    );
    assert_eq!(vault.deleted.lock().unwrap().as_slice(), &[key]);
}

const GAME_ONE: &str =
    "[Event \"Rated game\"]\n[UTCDate \"2024.01.02\"]\n[UTCTime \"03:04:05\"]\n\n1. e4 e5 1-0\n\n";
const GAME_TWO: &str = "[Event \"Rated game\"]\n[UTCDate \"2024.01.03\"]\n[UTCTime \"00:00:00\"]\n\n1. d4 d5 1/2-1/2\n\n";

#[tokio::test]
async fn lichess_download_streams_chunks_and_checkpoints_completed_games() {
    let http = Arc::new(FakeHttp::default());
    let first = format!("{GAME_ONE}[Ev");
    let second =
        "ent \"Next\"]\n[UTCDate \"2024.01.03\"]\n[UTCTime \"00:00:00\"]\n\n1. d4 d5 1/2-1/2\n\n"
            .to_owned();
    assert!(second.starts_with("ent "));
    let total = (first.len() + second.len()) as u64;
    http.streams.lock().unwrap().push_back(Ok(vec![
        first.clone().into_bytes(),
        second.clone().into_bytes(),
    ]));
    let vault = FakeVault::new(TokenStorage::Persisted);
    let flow = make_flow(http.clone(), vault, FakeLoopback::new());
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        Some(token("secret")),
        TokenStorage::Persisted,
    );
    let sink = Arc::new(FakeSink::default());
    let report = flow
        .download_games(
            &session,
            DownloadOptions {
                since: Some(DownloadCursor::new(1_700_000_000)),
                sink: sink.clone(),
                cancel: &Cancel::new(),
            },
        )
        .await
        .unwrap();
    assert_eq!(report.provider, Provider::Lichess);
    assert_eq!(report.username, "Alice");
    assert_eq!(report.games, 2);
    assert_eq!(
        report.last_game_at,
        Some(DownloadCursor::new(1_704_240_000))
    );
    assert_eq!(report.bytes, total);
    assert_eq!(sink.text(), format!("{first}{second}"));
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![
            DownloadCursor::new(1_704_164_645),
            DownloadCursor::new(1_704_240_000),
        ]
    );
    {
        let requests = http.stream_requests.lock().unwrap();
        assert_eq!(
            requests[0].url,
            "https://lichess.org/api/games/user/Alice?perfType=ultraBullet,bullet,blitz,rapid,classical,correspondence&rated=true&sort=dateAsc&since=1700000000"
        );
        assert_eq!(
            requests[0].token.as_ref().map(AccessToken::secret),
            Some("secret")
        );
    }
}

#[tokio::test]
async fn lichess_download_without_games_keeps_since_and_reports_empty_body() {
    let http = Arc::new(FakeHttp::default());
    http.streams.lock().unwrap().push_back(Ok(Vec::new()));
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
            DownloadOptions {
                since: Some(DownloadCursor::new(10)),
                sink: sink.clone(),
                cancel: &Cancel::new(),
            },
        )
        .await
        .unwrap();
    assert_eq!(report.games, 0);
    assert_eq!(report.bytes, 0);
    assert_eq!(report.last_game_at, Some(DownloadCursor::new(10)));
    assert!(sink.checkpoints.lock().unwrap().is_empty());
    assert!(http.stream_requests.lock().unwrap()[0].token.is_none());
}

#[tokio::test]
async fn lichess_download_propagates_stream_and_sink_errors() {
    let session = AccountSession::new(
        Provider::Lichess,
        profile("Alice"),
        None,
        TokenStorage::Persisted,
    );
    let http = Arc::new(FakeHttp::default());
    http.streams
        .lock()
        .unwrap()
        .push_back(Err(AccountError::Offline));
    let flow = make_flow(
        http.clone(),
        FakeVault::new(TokenStorage::Persisted),
        FakeLoopback::new(),
    );
    let sink = Arc::new(FakeSink::default());
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink,
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::Offline)
    );

    http.streams
        .lock()
        .unwrap()
        .push_back(Ok(vec![GAME_ONE.as_bytes().to_vec()]));
    let failing = Arc::new(FakeSink {
        fail_write: true,
        ..FakeSink::default()
    });
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: failing,
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::Storage)
    );

    http.streams.lock().unwrap().push_back(Ok(vec![
        GAME_ONE.as_bytes().to_vec(),
        GAME_TWO.as_bytes().to_vec(),
    ]));
    let failing = Arc::new(FakeSink {
        fail_checkpoint: true,
        ..FakeSink::default()
    });
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: failing,
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::Storage)
    );

    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: Arc::new(FakeSink::default()),
                cancel: &cancel,
            },
        )
        .await,
        Err(AccountError::Cancelled)
    );
}

#[tokio::test]
async fn tracker_ignores_invalid_tags_and_handles_idle_games() {
    let sink = Arc::new(FakeSink::default());
    let tracker = fetch::TrackingSink::new(sink.clone());
    let pgn = concat!(
        "not a tag\n",
        "[Event \"A\"]\n",
        "[UTCDate \"2024.02.30\"]\n",
        "[UTCTime \"12:00:00\"]\n",
        "[UTCDate \"2024.02.29\"]\n",
        "[UTCTime \"23:59:59\"]\n",
        "[Event \"B\"]\n",
        "[UTCDate \"bad\"]\n",
        "[UTCTime \"24:00:00\"]\n",
        "[Event \"C\"]\n",
        "[UTCDate \"2024.2.3\"]\n",
        "[UTCTime \"04:05:06x\"]\n",
        "\u{00ff} invalid utf8 line\n",
    );
    let mut bytes = pgn.as_bytes().to_vec();
    bytes.extend_from_slice(&[0xff, b'\n']);
    tracker.write(&bytes).unwrap();
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![DownloadCursor::new(1_709_251_199)]
    );
    tracker.finish().unwrap();
    assert_eq!(tracker.games(), 3);
    assert_eq!(
        tracker.last_cursor(),
        Some(DownloadCursor::new(1_709_251_199))
    );
    assert_eq!(sink.writes.lock().unwrap().len(), 1);
    assert_eq!(tracker.bytes(), bytes.len() as u64);
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![DownloadCursor::new(1_709_251_199)]
    );
}

#[tokio::test]
async fn chess_com_download_filters_months_writes_games_and_checkpoints() {
    let http = Arc::new(FakeHttp::default());
    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2023/12".to_owned(),
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
        "https://api.chess.com/pub/player/alice/games/2024/02".to_owned(),
        "https://api.chess.com/bad/url".to_owned(),
    ]));
    http.games.lock().unwrap().push_back(Ok(vec![
        DownloadedGame {
            pgn: "game-one".to_owned(),
            end_time: Some(1_705_276_800),
        },
        DownloadedGame {
            pgn: "game-two".to_owned(),
            end_time: None,
        },
    ]));
    http.games
        .lock()
        .unwrap()
        .push_back(Ok(vec![DownloadedGame {
            pgn: "game-three".to_owned(),
            end_time: Some(1_706_745_600),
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
            DownloadOptions {
                since: Some(DownloadCursor::new(1_705_276_800)),
                sink: sink.clone(),
                cancel: &Cancel::new(),
            },
        )
        .await
        .unwrap();
    assert_eq!(report.provider, Provider::ChessCom);
    assert_eq!(report.games, 3);
    assert_eq!(report.bytes, 32);
    assert_eq!(
        report.last_game_at,
        Some(DownloadCursor::new(1_706_745_600))
    );
    assert_eq!(sink.text(), "game-one\n\ngame-two\n\ngame-three\n\n");
    assert_eq!(
        *sink.checkpoints.lock().unwrap(),
        vec![
            DownloadCursor::new(1_705_276_800),
            DownloadCursor::new(1_706_745_600),
        ]
    );
    {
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
    assert_eq!(
        http.archive_requests.lock().unwrap()[0].url,
        "https://api.chess.com/pub/player/alice/games/archives"
    );
}

#[tokio::test]
async fn chess_com_download_handles_no_archives_and_cancellation_between_games() {
    let http = Arc::new(FakeHttp::default());
    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2023/01".to_owned(),
    ]));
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
    let report = flow
        .download_games(
            &session,
            DownloadOptions {
                since: Some(DownloadCursor::new(1_705_276_800)),
                sink: Arc::new(FakeSink::default()),
                cancel: &Cancel::new(),
            },
        )
        .await
        .unwrap();
    assert_eq!(report.games, 0);
    assert_eq!(
        report.last_game_at,
        Some(DownloadCursor::new(1_705_276_800))
    );
    assert!(http.game_requests.lock().unwrap().is_empty());

    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
    ]));
    http.games.lock().unwrap().push_back(Ok(vec![
        DownloadedGame {
            pgn: "one".to_owned(),
            end_time: Some(20),
        },
        DownloadedGame {
            pgn: "two".to_owned(),
            end_time: Some(30),
        },
    ]));
    let cancel = Cancel::new();
    let sink = Arc::new(FakeSink {
        cancel_on_write: Some(cancel.clone()),
        ..FakeSink::default()
    });
    let error = flow
        .download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: sink.clone(),
                cancel: &cancel,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error, AccountError::Cancelled);
    assert_eq!(sink.writes.lock().unwrap().len(), 1);
    assert!(sink.checkpoints.lock().unwrap().is_empty());

    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: Arc::new(FakeSink::default()),
                cancel: &cancel,
            },
        )
        .await,
        Err(AccountError::Cancelled)
    );
}

#[tokio::test]
async fn chess_com_download_propagates_port_and_sink_errors() {
    let http = Arc::new(FakeHttp::default());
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
    http.archives
        .lock()
        .unwrap()
        .push_back(Err(AccountError::TooLarge));
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: Arc::new(FakeSink::default()),
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::TooLarge)
    );

    http.archives.lock().unwrap().push_back(Ok(vec![
        "https://api.chess.com/pub/player/alice/games/2024/01".to_owned(),
    ]));
    http.games
        .lock()
        .unwrap()
        .push_back(Err(AccountError::RateLimited { retry_after: None }));
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: Arc::new(FakeSink::default()),
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::RateLimited { retry_after: None })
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
        }]));
    let failing = Arc::new(FakeSink {
        fail_write: true,
        ..FakeSink::default()
    });
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: failing,
                cancel: &Cancel::new(),
            },
        )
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
        }]));
    let failing = Arc::new(FakeSink {
        fail_checkpoint: true,
        ..FakeSink::default()
    });
    assert_eq!(
        flow.download_games(
            &session,
            DownloadOptions {
                since: None,
                sink: failing,
                cancel: &Cancel::new(),
            },
        )
        .await,
        Err(AccountError::Storage)
    );
}

#[test]
fn error_messages_describe_each_failure_without_secrets() {
    let cases = [
        (AccountError::InvalidUsername, "account name"),
        (AccountError::InvalidToken, "token is empty"),
        (AccountError::NotAllowed, "disabled"),
        (AccountError::Offline, "reached"),
        (AccountError::TimedOut, "timed out"),
        (AccountError::TooLarge, "too large"),
        (
            AccountError::RateLimited { retry_after: None },
            "rate limited",
        ),
        (AccountError::Status { status: 401 }, "401"),
        (AccountError::Cancelled, "cancelled"),
        (AccountError::Malformed, "malformed"),
        (
            AccountError::InvalidResponse {
                message: "bad".to_owned(),
            },
            "bad",
        ),
        (AccountError::CallbackUnavailable, "callback"),
        (AccountError::OAuthStateMismatch, "match"),
        (AccountError::Storage, "written"),
    ];
    for (error, needle) in cases {
        let message = error.to_string();
        assert!(message.contains(needle), "{message}");
        assert!(!message.contains("secret"));
    }
    assert_eq!(
        AccountKey::new(Provider::Lichess, "Alice").storage_key(),
        "lichess:Alice"
    );
    assert_eq!(
        AccountKey::new(Provider::ChessCom, "Alice").storage_key(),
        "chesscom:Alice"
    );
    assert_eq!(Provider::Lichess.as_str(), "lichess");
    assert_eq!(Provider::ChessCom.as_str(), "chesscom");
    assert_eq!(
        format!(
            "{:?}",
            AccountFlow::new(
                Arc::new(FakeHttp::default()),
                FakeVault::new(TokenStorage::Persisted),
                FakeLoopback::new(),
            )
        ),
        "AccountFlow"
    );
    assert_eq!(token("").authorization_header(), None);
    assert_eq!(
        token("secret").authorization_header().as_deref(),
        Some("Bearer secret")
    );
}
