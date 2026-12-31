//! Chess servers, a key store and a browser in memory for the accounts page.

use futures_channel::oneshot;
use futures_util::FutureExt as _;
use futures_util::future::ready;
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountFlow, AccountHttp, AccountKey, AccountProfile,
    ArchiveRequest, ArchivesRequest, CallbackParams, CallbackRequest, DownloadCursor,
    DownloadedGame, GameInbox, LichessGamesRequest, LoopbackListener, OAuthCallback, PgnSink,
    ProfileRequest, RevokeRequest, TokenExchangeRequest, TokenStorage, TokenVault,
};

use super::*;
use crate::open_window::AccountPorts;

type Browser = oneshot::Sender<Result<CallbackParams, AccountError>>;

/// One game as Lichess sends it.
pub(super) fn pgn(id: &str, second: u32) -> String {
    format!(
        "[Event \"Rated\"]\n[Site \"https://lichess.org/{id}\"]\n[UTCDate \"2024.01.02\"]\n\
         [UTCTime \"03:04:{second:02}\"]\n\n1. e4 *\n\n"
    )
}

#[derive(Default)]
pub(super) struct FakeAccounts {
    pub(super) tokens: Mutex<HashMap<AccountKey, AccessToken>>,
    /// Fails every request but the download.
    pub(super) failure: Mutex<Option<AccountError>>,
    /// Games Lichess sends, then how the download ends.
    pub(super) games: Mutex<Vec<String>>,
    pub(super) breaks_off: Mutex<Option<AccountError>>,
    /// Holds the download open after its games until it is cancelled.
    pub(super) endless: AtomicBool,
    pub(super) blitz: Mutex<Option<u32>>,
    pub(super) asked: Mutex<Vec<String>>,
    pub(super) revoked: Mutex<Vec<String>>,
    pub(super) inbox: Mutex<BTreeMap<PathBuf, String>>,
    browser: Mutex<Option<(String, Browser)>>,
}

impl FakeAccounts {
    pub(super) fn ports(self: &Arc<Self>) -> AccountPorts {
        AccountPorts {
            flow: Arc::new(AccountFlow::new(
                Arc::clone(self) as Arc<dyn AccountHttp>,
                Arc::clone(self) as Arc<dyn TokenVault>,
                Arc::new(Computer(Arc::clone(self))),
            )),
            inbox: Arc::new(Computer(Arc::clone(self))),
        }
    }

    /// The user allows access on the page of Lichess.
    pub(super) fn allow_in_browser(&self) {
        let (state, browser) = lock(&self.browser).take().expect("a page is open");
        let code = "code".to_owned();
        drop(browser.send(Ok(CallbackParams { code, state })));
    }

    pub(super) fn take_asked(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.asked))
    }

    fn answer<T: Send + 'static>(&self, value: T) -> BoxFuture<'static, Result<T, AccountError>> {
        let failure = lock(&self.failure).clone();
        Box::pin(ready(failure.map_or(Ok(value), Err)))
    }
}

impl AccountHttp for FakeAccounts {
    fn fetch_profile(
        &self,
        request: ProfileRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<AccountProfile, AccountError>> {
        lock(&self.asked).push(request.url);
        let username = request.username.unwrap_or_else(|| "Alice".to_owned());
        let mut profile = AccountProfile {
            username,
            ..AccountProfile::default()
        };
        profile.ratings.blitz = *lock(&self.blitz);
        self.answer(profile)
    }

    fn exchange_code(
        &self,
        _: TokenExchangeRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<AccessToken, AccountError>> {
        self.answer(AccessToken::new("fresh"))
    }

    fn revoke_token(
        &self,
        request: RevokeRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        lock(&self.revoked).push(request.token.secret().to_owned());
        self.answer(())
    }

    fn list_archives(
        &self,
        _: ArchivesRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<String>, AccountError>> {
        self.answer(Vec::new())
    }

    fn fetch_games(
        &self,
        _: ArchiveRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<DownloadedGame>, AccountError>> {
        self.answer(Vec::new())
    }

    fn stream_lichess_games(
        &self,
        request: LichessGamesRequest,
        cancel: Cancel,
        sink: Arc<dyn PgnSink>,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        let token = request.token.map(|token| token.secret().to_owned());
        lock(&self.asked).push(format!("{} {token:?}", request.url));
        let games = lock(&self.games).clone();
        let end = lock(&self.breaks_off).clone();
        let endless = self.endless.load(Ordering::SeqCst);
        Box::pin(async move {
            for game in games {
                sink.write(game.as_bytes())?;
            }
            if endless {
                cancel.cancelled().await;
                return Err(RequestError::Cancelled.into());
            }
            end.map_or(Ok(()), Err)
        })
    }
}

impl TokenVault for FakeAccounts {
    fn save(
        &self,
        key: AccountKey,
        token: AccessToken,
    ) -> BoxFuture<'static, Result<TokenStorage, AccountError>> {
        lock(&self.tokens).insert(key, token);
        Box::pin(ready(Ok(TokenStorage::Persisted)))
    }

    fn load(
        &self,
        key: AccountKey,
    ) -> BoxFuture<'static, Result<Option<AccessToken>, AccountError>> {
        let token = lock(&self.tokens).get(&key).cloned();
        self.answer(token)
    }

    fn delete(&self, key: AccountKey) -> BoxFuture<'static, Result<(), AccountError>> {
        lock(&self.tokens).remove(&key);
        Box::pin(ready(Ok(())))
    }
}

/// The browser and the disk of the user.
struct Computer(Arc<FakeAccounts>);

impl LoopbackListener for Computer {
    fn bind(&self) -> Result<Box<dyn OAuthCallback>, AccountError> {
        Ok(Box::new(Self(Arc::clone(&self.0))))
    }
}

impl OAuthCallback for Computer {
    fn redirect_uri(&self) -> &str {
        "http://127.0.0.1:1/callback"
    }

    fn wait(
        self: Box<Self>,
        request: CallbackRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>> {
        let (sender, receiver) = oneshot::channel();
        *lock(&self.0.browser) = Some((request.expected_state, sender));
        Box::pin(async move {
            futures_util::select_biased! {
                answer = receiver.fuse() => answer.unwrap_or(Err(AccountError::Denied)),
                () = cancel.cancelled().fuse() => Err(RequestError::Cancelled.into()),
            }
        })
    }
}

impl GameInbox for Computer {
    fn open(&self, account: &AccountKey) -> Result<(PathBuf, Arc<dyn PgnSink>), AccountError> {
        let path = PathBuf::from(format!("/inbox/{}.pgn", account.username));
        lock(&self.0.inbox).insert(path.clone(), String::new());
        let file = InboxFile {
            path: path.clone(),
            accounts: Arc::clone(&self.0),
        };
        Ok((path, Arc::new(file)))
    }

    fn remove(&self, file: &Path) {
        lock(&self.0.inbox).remove(file);
    }
}

struct InboxFile {
    path: PathBuf,
    accounts: Arc<FakeAccounts>,
}

impl PgnSink for InboxFile {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        let text = String::from_utf8_lossy(chunk);
        let mut inbox = lock(&self.accounts.inbox);
        inbox.entry(self.path.clone()).or_default().push_str(&text);
        Ok(())
    }

    fn checkpoint(&self, _: DownloadCursor) -> Result<(), AccountError> {
        Ok(())
    }
}
