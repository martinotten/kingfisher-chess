//! Signing in to Lichess through the browser and keeping the own games in a database.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Mutex};

use futures_util::future::{BoxFuture, ready};
use gpui::TestAppContext;
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountFlow, AccountHttp, AccountKey, AccountProfile,
    ArchiveRequest, ArchivesRequest, DownloadedGame, LichessGamesRequest, PgnSink, ProfileRequest,
    RevokeRequest, TokenExchangeRequest, TokenStorage, TokenVault,
};
use kingfisher_app::explore_online::{ExplorerError, ExplorerHttp, ExplorerRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_desktop::connect_servers::Servers;
use kingfisher_network::connect_account::LoopbackServer;
use tempfile::tempdir;
use tokio::runtime::Handle;
use url::Url;

use crate::drive_program::Program;

const TOKEN: &str = "lio_journey";
const PLAYED: &str = r#"{"white": 5, "draws": 3, "black": 2,
    "moves": [{"uci": "e2e4", "white": 5, "draws": 3, "black": 2}], "opening": null}"#;
const FIRST: &str = "[Event \"Rated blitz game\"]\n[Site \"https://lichess.org/aaaaaaaa\"]\n\
    [White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n[UTCDate \"2024.01.02\"]\n\
    [UTCTime \"10:00:00\"]\n\n1. e4 e5 2. Nf3 1-0\n\n\n";
const SECOND: &str = "[Event \"Rated blitz game\"]\n[Site \"https://lichess.org/bbbbbbbb\"]\n\
    [White \"Carol\"]\n[Black \"Alice\"]\n[Result \"0-1\"]\n[UTCDate \"2024.01.03\"]\n\
    [UTCTime \"10:00:00\"]\n\n1. d4 d5 0-1\n\n\n";

/// Lichess with one member; it knows only requests with the right token.
#[derive(Default)]
struct Lichess {
    games: Mutex<Vec<&'static str>>,
    asked: Mutex<Vec<String>>,
    /// The key store of the computer.
    keys: Mutex<HashMap<AccountKey, AccessToken>>,
}

type Answer<T> = BoxFuture<'static, Result<T, AccountError>>;

fn answer<T: Send + 'static>(value: T) -> Answer<T> {
    Box::pin(ready(Ok(value)))
}

impl Lichess {
    fn servers(self: &Arc<Self>, runtime: &Handle) -> Servers {
        Servers {
            accounts: AccountFlow::new(
                Arc::clone(self) as Arc<dyn AccountHttp>,
                Arc::clone(self) as Arc<dyn TokenVault>,
                Arc::new(LoopbackServer::new().on_runtime(runtime.clone())),
            ),
            explorer: Arc::clone(self) as Arc<dyn ExplorerHttp>,
            ..Servers::unreachable()
        }
    }

    async fn start<'a>(self: &Arc<Self>, cx: &'a mut TestAppContext, home: &Path) -> Program<'a> {
        Program::start_with(cx, home, &[], |_, runtime| self.servers(runtime)).await
    }

    fn send(&self, games: &[&'static str]) {
        *self.games.lock().expect("lock") = games.to_vec();
    }
}

impl AccountHttp for Lichess {
    fn fetch_profile(&self, _: ProfileRequest, _: Cancel) -> Answer<AccountProfile> {
        let mut profile = AccountProfile {
            username: "Alice".to_owned(),
            ..AccountProfile::default()
        };
        profile.ratings.blitz = Some(1850);
        answer(profile)
    }

    fn exchange_code(&self, request: TokenExchangeRequest, _: Cancel) -> Answer<AccessToken> {
        assert_eq!(request.code, "from-browser");
        answer(AccessToken::new(TOKEN))
    }

    fn revoke_token(&self, _: RevokeRequest, _: Cancel) -> Answer<()> {
        answer(())
    }

    fn list_archives(&self, _: ArchivesRequest, _: Cancel) -> Answer<Vec<String>> {
        answer(Vec::new())
    }

    fn fetch_games(&self, _: ArchiveRequest, _: Cancel) -> Answer<Vec<DownloadedGame>> {
        answer(Vec::new())
    }

    fn stream_lichess_games(
        &self,
        request: LichessGamesRequest,
        _: Cancel,
        sink: Arc<dyn PgnSink>,
    ) -> Answer<()> {
        self.asked.lock().expect("lock").push(request.url);
        let games = self.games.lock().expect("lock").clone();
        let sent = games
            .iter()
            .try_for_each(|game| sink.write(game.as_bytes()));
        Box::pin(ready(sent))
    }
}

impl TokenVault for Lichess {
    fn save(&self, key: AccountKey, token: AccessToken) -> Answer<TokenStorage> {
        self.keys.lock().expect("lock").insert(key, token);
        answer(TokenStorage::Persisted)
    }

    fn load(&self, key: AccountKey) -> Answer<Option<AccessToken>> {
        answer(self.keys.lock().expect("lock").get(&key).cloned())
    }

    fn delete(&self, key: AccountKey) -> Answer<()> {
        self.keys.lock().expect("lock").remove(&key);
        answer(())
    }
}

impl ExplorerHttp for Lichess {
    fn fetch(
        &self,
        request: ExplorerRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        let token = request.token.and_then(|token| token.authorization_header());
        let known = token.is_some_and(|token| token == format!("Bearer {TOKEN}"));
        let refused = ExplorerError::Request(RequestError::Status(401));
        let body = PLAYED.as_bytes().to_vec();
        Box::pin(ready(if known { Ok(body) } else { Err(refused) }))
    }
}

/// The person allows access: the browser goes to the address Lichess was given.
fn allow_in_browser(page: &str) -> String {
    let page = Url::parse(page).expect("page");
    let query: HashMap<_, _> = page.query_pairs().into_owned().collect();
    let sent = |name: &str| query.get(name).expect(name);
    let mut back = Url::parse(sent("redirect_uri")).expect("redirect");
    back.query_pairs_mut()
        .append_pair("code", "from-browser")
        .append_pair("state", sent("state"));
    let port = back.port().expect("port");
    let mut browser = TcpStream::connect(("127.0.0.1", port)).expect("the program listens");
    let path = format!("{}?{}", back.path(), back.query().expect("query"));
    write!(
        browser,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    )
    .expect("asked");
    let mut shown = String::new();
    browser.read_to_string(&mut shown).expect("shown");
    shown
}

fn wait_for_text(program: &mut Program<'_>, text: &str) {
    program.wait_until(text, |program| program.accessibility().contains(text));
}

/// Opens the Lichess games beside a new game.
fn open_lichess_games(program: &mut Program<'_>) {
    program.press("ctrl-n");
    program.click("game-panel-tab-explorer");
    program.click("explorer-lichess");
}

fn load_games(program: &mut Program<'_>, result: &str) {
    program.press("ctrl-shift-a");
    program.click("account-load-0");
    wait_for_text(program, result);
}

#[gpui::test]
async fn a_person_signs_in_and_keeps_the_own_games(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let lichess = Arc::new(Lichess::default());
    lichess.send(&[FIRST]);

    let mut program = lichess.start(cx, profile.path()).await;
    program.wait_for("start-page");
    open_lichess_games(&mut program);
    program.click("online-sign-in");
    program.click("accounts-sign-in");
    let page = program.opened_url().expect("the browser opens");
    let shown = std::thread::spawn(move || allow_in_browser(&page));
    wait_for_text(&mut program, "Alice, Lichess · signed in, Blitz 1850");
    let shown = shown.join().expect("browser");
    assert!(shown.contains("You are signed in."), "{shown}");
    load_games(&mut program, "1 new game loaded.");
    program.click("account-show-0");
    program.wait_for("find-game-row-0");
    program.press("ctrl-shift-g");
    program.wait_for("explore-move-0");
    program.ask_to_quit();
    program.wait_for_end();

    // Another day there is one more game; the sign-in is still known.
    lichess.send(&[FIRST, SECOND]);
    let mut program = lichess.start(cx, profile.path()).await;
    program.wait_for("edit-game-view");
    load_games(&mut program, "1 new game loaded.");
    program.click("account-show-0");
    program.wait_for("find-game-row-1");
    program.double_click("find-game-row-0");
    program.wait_for("edit-game-view");
    open_lichess_games(&mut program);
    program.wait_for("explore-move-0");
    program.ask_to_quit();
    program.wait_for_end();
    let asked = lichess.asked.lock().expect("lock");
    assert!(!asked[0].contains("since="), "{asked:?}");
    assert!(asked[1].contains("since="), "{asked:?}");
}
