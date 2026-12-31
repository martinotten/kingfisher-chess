//! The accounts page in the window: signing in, finding players and keeping their games.

use kingfisher_app::connect_account::{
    ACCOUNTS_KEY, AccessToken, AccountError, AccountKey, KnownAccounts, Provider,
};
use kingfisher_app::explore_online::{OnlineSettings, OnlineSource};

use super::store_accounts::pgn;
use super::*;

const PROFILE: &str = "https://lichess.org/api/user/Alice";

struct Accounts {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

fn alice() -> AccountKey {
    AccountKey::new(Provider::Lichess, "Alice")
}

impl Accounts {
    async fn open(cx: &mut TestAppContext, harness: Harness) -> Self {
        let (handle, visual) = open_workspace(cx, harness.services()).await;
        let mut accounts = Self {
            harness,
            handle,
            visual,
        };
        accounts.settle();
        accounts.press("ctrl-shift-a");
        accounts
    }

    /// Opens the page with Alice on the list.
    async fn with_alice(cx: &mut TestAppContext, harness: Harness) -> Self {
        let mut accounts = Self::open(cx, harness).await;
        accounts.look_up("Alice");
        assert_eq!(accounts.harness.accounts.take_asked(), [PROFILE]);
        accounts
    }

    fn settle(&mut self) {
        settle(&mut self.visual, &self.harness);
        pump_ui(&mut self.visual);
        draw(&mut self.visual);
    }

    fn click(&mut self, id: &str) {
        draw(&mut self.visual);
        click_debug(&mut self.visual, id);
        self.settle();
    }

    fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.settle();
    }

    fn look_up(&mut self, name: &str) {
        self.click("accounts-name");
        self.visual.simulate_input(name);
        self.press("enter");
    }

    fn shows(&mut self, id: &'static str) -> bool {
        draw(&mut self.visual);
        self.visual.debug_bounds(id).is_some()
    }

    fn says(&mut self, text: &str) -> bool {
        a11y(&mut self.visual).contains(text)
    }

    /// The accounts as they are written on disk.
    fn stored(&self) -> KnownAccounts {
        KnownAccounts::load(self.harness.choices.as_ref()).0
    }

    fn send(&self, games: &[(&str, u32)]) {
        let games = games.iter().map(|(id, second)| pgn(id, *second));
        *lock(&self.harness.accounts.games) = games.collect();
    }

    fn database(&self) -> PathBuf {
        self.harness.dir.join("databases/lichess-Alice.duckdb")
    }

    /// The import wrote the database file.
    fn database_exists(&self) {
        self.harness.fs.put(&self.database(), "a database");
    }
}

#[gpui::test]
async fn signing_in_opens_the_browser_and_unlocks_the_lichess_games(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let settings = OnlineSettings {
        source: Some(OnlineSource::Lichess),
        ..OnlineSettings::default()
    };
    settings.save(harness.choices.as_ref()).expect("chosen");
    let mut accounts = Accounts::open(cx, harness).await;
    accounts.click("accounts-sign-in");
    let page = accounts.visual.opened_url().expect("browser");
    assert!(page.starts_with("https://lichess.org/oauth?"), "{page}");
    assert!(accounts.says("Allow access in your browser"));
    accounts.harness.accounts.allow_in_browser();
    accounts.settle();
    assert!(accounts.says("Alice, Lichess · signed in"));
    assert_eq!(accounts.stored().list().len(), 1);
    let written = accounts.harness.choices.read(ACCOUNTS_KEY);
    assert!(!written.expect("written").contains("fresh"));

    // The token goes with the questions of the explorer, also after a restart.
    let tokens = |accounts: &Accounts| accounts.harness.online.take_tokens();
    accounts.press("ctrl-shift-g");
    accounts.click("start-new-game");
    accounts.click("game-panel-tab-explorer");
    accounts
        .visual
        .executor()
        .advance_clock(Duration::from_secs(1));
    accounts.settle();
    assert_eq!(tokens(&accounts), ["Bearer fresh"]);
    let restarted = accounts.harness.restarted();
    let mut accounts = Accounts::open(cx, restarted).await;
    assert!(accounts.says("Alice, Lichess · signed in"));
    accounts.press("ctrl-shift-g");
    accounts.click("start-new-game");
    accounts.click("game-panel-tab-explorer");
    accounts
        .visual
        .executor()
        .advance_clock(Duration::from_secs(1));
    accounts.settle();
    assert_eq!(tokens(&accounts), ["Bearer fresh"]);
}

#[gpui::test]
async fn a_sign_in_asks_again_only_what_lichess_refused(cx: &mut TestAppContext) {
    for (source, failure, asked_again) in [
        (OnlineSource::Lichess, RequestError::Status(401), 1),
        (OnlineSource::Masters, RequestError::Offline, 0),
    ] {
        let harness = Harness::new();
        let settings = OnlineSettings {
            source: Some(source),
            ..OnlineSettings::default()
        };
        settings.save(harness.choices.as_ref()).expect("chosen");
        *lock(&harness.online.failure) = Some(failure);
        let mut accounts = Accounts::open(cx, harness).await;
        accounts.click("accounts-sign-in");
        accounts.press("ctrl-shift-g");
        accounts.click("start-new-game");
        accounts.click("game-panel-tab-explorer");
        let wait = |accounts: &mut Accounts| {
            let clock = accounts.visual.executor();
            clock.advance_clock(Duration::from_secs(1));
            accounts.settle();
            accounts.harness.online.take_asked().len()
        };
        assert_eq!(wait(&mut accounts), 1);
        assert!(accounts.shows("online-problem"));
        *lock(&accounts.harness.online.failure) = None;
        accounts.harness.accounts.allow_in_browser();
        accounts.settle();
        assert_eq!(wait(&mut accounts), asked_again, "{source:?}");
        assert_eq!(accounts.shows("online-problem"), asked_again == 0);
    }
}

#[gpui::test]
async fn a_sign_in_can_be_given_up_or_replaced(cx: &mut TestAppContext) {
    let mut accounts = Accounts::open(cx, Harness::new()).await;
    accounts.click("accounts-sign-in");
    accounts.click("accounts-cancel");
    assert!(accounts.shows("accounts-sign-in"));
    assert!(!accounts.shows("accounts-problem"));
    *lock(&accounts.harness.accounts.failure) = Some(AccountError::UnknownPlayer);
    accounts.look_up("Nobody");
    assert!(accounts.says("There is no player with this name."));
    assert!(accounts.stored().list().is_empty());
    accounts.click("accounts-sign-in");
    assert!(!accounts.shows("accounts-problem"));
}

#[gpui::test]
async fn an_expired_sign_in_leads_back_to_the_accounts(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let settings = OnlineSettings {
        source: Some(OnlineSource::Lichess),
        ..OnlineSettings::default()
    };
    settings.save(harness.choices.as_ref()).expect("chosen");
    let mut accounts = Accounts::open(cx, harness).await;
    accounts.click("accounts-sign-in");
    accounts.harness.accounts.allow_in_browser();
    accounts.settle();
    *lock(&accounts.harness.online.failure) = Some(RequestError::Status(401));
    accounts.press("ctrl-shift-g");
    accounts.click("start-new-game");
    accounts.click("game-panel-tab-explorer");
    accounts
        .visual
        .executor()
        .advance_clock(Duration::from_secs(1));
    accounts.settle();
    accounts.click("online-sign-in");
    assert!(accounts.shows("connect-account-view"));
    assert!(accounts.shows("account-sign-in-0"), "signed out");
    assert!(!accounts.stored().list()[0].signed_in());
}

#[gpui::test]
async fn signing_out_and_removing_withdraw_the_access(cx: &mut TestAppContext) {
    let mut accounts = Accounts::open(cx, Harness::new()).await;
    for button in ["account-sign-out-0", "account-remove-0"] {
        accounts.click("accounts-sign-in");
        accounts.harness.accounts.allow_in_browser();
        accounts.settle();
        accounts.click(button);
        let revoked = std::mem::take(&mut *lock(&accounts.harness.accounts.revoked));
        assert_eq!(revoked, ["fresh"], "{button}");
        assert!(lock(&accounts.harness.accounts.tokens).is_empty());
        let known = accounts.stored();
        assert!(known.list().iter().all(|known| !known.signed_in()));
    }
    assert!(accounts.stored().list().is_empty());
    assert!(!accounts.shows("workspace-problem-box"));

    // Lichess is out of reach: the user learns what is left to do.
    accounts.click("accounts-sign-in");
    accounts.harness.accounts.allow_in_browser();
    accounts.settle();
    *lock(&accounts.harness.accounts.failure) = Some(RequestError::Offline.into());
    accounts.click("account-sign-out-0");
    assert!(accounts.says("Lichess could not be told"));
    assert!(lock(&accounts.harness.accounts.tokens).is_empty());
}

#[gpui::test]
async fn a_key_store_that_lost_the_token_ends_the_sign_in(cx: &mut TestAppContext) {
    let mut accounts = Accounts::open(cx, Harness::new()).await;
    accounts.click("accounts-sign-in");
    accounts.harness.accounts.allow_in_browser();
    accounts.settle();
    for (failure, signed_in) in [(Some(AccountError::KeyStore), true), (None, false)] {
        lock(&accounts.harness.accounts.tokens).clear();
        *lock(&accounts.harness.accounts.failure) = failure;
        let restarted = accounts.harness.restarted();
        accounts = Accounts::open(cx, restarted).await;
        assert_eq!(accounts.stored().list()[0].signed_in(), signed_in);
    }
}

#[gpui::test]
async fn new_games_are_added_to_the_database_of_the_account(cx: &mut TestAppContext) {
    let mut accounts = Accounts::with_alice(cx, Harness::new()).await;
    accounts.send(&[("one", 5), ("two", 6)]);
    *lock(&accounts.harness.accounts.blitz) = Some(1900);
    accounts.click("account-load-0");
    assert!(accounts.says("2 new games loaded.") && accounts.says("Blitz 1900"));
    let asked = accounts.harness.accounts.take_asked();
    assert_eq!(asked[0], PROFILE, "the ratings are renewed, too");
    assert!(!asked[1].contains("since="), "{asked:?}");
    let created = accounts.harness.databases.create_calls();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].target, accounts.database());
    assert_eq!(created[0].title, "Alice (Lichess)");
    let import = (accounts.database(), vec![PathBuf::from("/inbox/Alice.pgn")]);
    assert_eq!(accounts.harness.databases.import_calls(), [import]);
    assert!(lock(&accounts.harness.accounts.inbox).is_empty());
    let known = accounts.stored();
    let games = known.list()[0].games().expect("stored");
    assert_eq!(games.database, accounts.database());
    let until = games.until.as_ref().expect("until");
    assert_eq!(until.milliseconds(), 1_704_164_646_000);

    // Only newer games are asked for; without any, the database stays as it is.
    accounts.database_exists();
    accounts.send(&[("two", 6)]);
    accounts.click("account-load-0");
    assert!(accounts.says("No new games."));
    let asked = accounts.harness.accounts.take_asked();
    assert!(asked[1].contains("since=1704164646000"), "{asked:?}");
    assert_eq!(accounts.harness.databases.import_calls().len(), 1);
    assert_eq!(accounts.stored(), known);
    assert!(lock(&accounts.harness.accounts.inbox).is_empty());
    accounts.send(&[("two", 6), ("three", 7)]);
    accounts.click("account-load-0");
    assert_eq!(accounts.harness.databases.create_calls().len(), 1);
    assert_eq!(accounts.harness.databases.import_calls().len(), 2);

    accounts.click("account-show-0");
    assert!(accounts.shows("find-games-view"));
    accounts.click("sidebar-accounts");
    accounts.click("account-profile-0");
    assert!(accounts.shows("player-view"));
    assert_eq!(accounts.harness.databases.read_players(), ["Alice"]);
}

#[gpui::test]
async fn games_that_arrived_are_kept_when_the_download_breaks_off(cx: &mut TestAppContext) {
    let mut accounts = Accounts::with_alice(cx, Harness::new()).await;
    accounts.send(&[("one", 5), ("two", 6)]);
    *lock(&accounts.harness.accounts.breaks_off) = Some(RequestError::Offline.into());
    accounts.click("account-load-0");
    assert_eq!(accounts.harness.databases.import_calls().len(), 1);
    assert!(accounts.shows("account-problem-0"));
    let known = accounts.stored();
    let until = known.list()[0].games().expect("stored").until.clone();
    // The second game was not complete: the next one had not begun.
    assert_eq!(until.expect("until").milliseconds(), 1_704_164_645_000);
}

#[gpui::test]
async fn a_running_download_can_be_stopped(cx: &mut TestAppContext) {
    let mut accounts = Accounts::with_alice(cx, Harness::new()).await;
    accounts.send(&[("one", 5), ("two", 6)]);
    accounts
        .harness
        .accounts
        .endless
        .store(true, Ordering::SeqCst);
    accounts.click("account-load-0");
    assert!(accounts.says("Loading: 1 game received…"));
    accounts.click("account-stop-0");
    assert!(!accounts.shows("account-stop-0"));
    assert!(!accounts.shows("account-problem-0"), "that was no failure");
    assert_eq!(accounts.harness.databases.import_calls().len(), 1);
}

#[gpui::test]
async fn quitting_during_a_download_keeps_what_arrived(cx: &mut TestAppContext) {
    let mut accounts = Accounts::with_alice(cx, Harness::new()).await;
    accounts.send(&[("one", 5), ("two", 6)]);
    accounts
        .harness
        .accounts
        .endless
        .store(true, Ordering::SeqCst);
    accounts.click("account-load-0");
    accounts.visual.simulate_close();
    accounts.settle();
    accounts.click("dialog-choice-cancel");
    assert!(accounts.says("Loading: 1 game received…"));
    accounts.visual.simulate_close();
    accounts.settle();
    draw(&mut accounts.visual);
    click_debug(&mut accounts.visual, "dialog-choice-quit_database");
    settle(&mut accounts.visual, &accounts.harness);
    accounts.visual.run_until_parked();
    assert_eq!(accounts.harness.databases.import_calls().len(), 1);
    assert!(accounts.stored().list()[0].games().is_some());
    assert!(accounts.handle.root(cx).is_err(), "the window is closed");
}

#[gpui::test]
async fn removing_an_account_stops_its_download_for_good(cx: &mut TestAppContext) {
    let mut accounts = Accounts::with_alice(cx, Harness::new()).await;
    accounts.send(&[("one", 5), ("two", 6)]);
    accounts
        .harness
        .accounts
        .endless
        .store(true, Ordering::SeqCst);
    accounts.click("account-load-0");
    accounts.click("account-remove-0");
    assert!(accounts.stored().list().is_empty());
    let busy = workspace_click(&accounts.handle, &mut accounts.visual, |workspace, _| {
        workspace.is_filling_databases()
    });
    assert!(!busy);
}

#[gpui::test]
async fn an_account_follows_its_database(cx: &mut TestAppContext) {
    let mut accounts = Accounts::with_alice(cx, Harness::new()).await;
    accounts.send(&[("one", 5)]);
    accounts.click("account-load-0");
    accounts.harness.accounts.take_asked();
    let old = accounts.database();
    let new = accounts.harness.dir.join("databases/mine.duckdb");
    accounts.harness.fs.put(&new, "a database");
    workspace_click(&accounts.handle, &mut accounts.visual, |workspace, cx| {
        workspace.forget_database(&old, Some(&new), cx);
    });
    accounts.settle();
    accounts.send(&[("one", 5), ("two", 6)]);
    accounts.click("account-load-0");
    let asked = accounts.harness.accounts.take_asked();
    assert!(asked[1].contains("since="), "{asked:?}");
    let imports = accounts.harness.databases.import_calls();
    assert_eq!(imports.last().map(|(database, _)| database), Some(&new));

    workspace_click(&accounts.handle, &mut accounts.visual, |workspace, cx| {
        workspace.forget_database(&new, None, cx);
    });
    accounts.settle();
    accounts.click("account-load-0");
    let asked = accounts.harness.accounts.take_asked();
    assert!(!asked[1].contains("since="), "everything once more");
    let known = accounts.stored();
    let games = known.find(&alice()).and_then(|known| known.games());
    assert_eq!(games.map(|games| &games.database), Some(&old));
}

#[gpui::test]
async fn a_token_is_used_for_the_download_and_may_be_refused(cx: &mut TestAppContext) {
    let mut accounts = Accounts::open(cx, Harness::new()).await;
    accounts.click("accounts-sign-in");
    accounts.harness.accounts.allow_in_browser();
    accounts.settle();
    accounts.harness.accounts.take_asked();
    *lock(&accounts.harness.accounts.breaks_off) = Some(RequestError::Status(401).into());
    accounts.click("account-load-0");
    let asked = accounts.harness.accounts.take_asked();
    assert!(asked[1].ends_with("Some(\"fresh\")"), "{asked:?}");
    assert!(accounts.says("Lichess no longer accepts the sign-in."));
    assert!(accounts.shows("account-sign-in-0"));
    let token = AccessToken::new("fresh");
    assert!(
        lock(&accounts.harness.accounts.tokens)
            .values()
            .any(|kept| kept == &token)
    );
}
