use std::cell::RefCell;

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountGames, AccountProfile, AccountSession, Contact, Provider,
    TokenStorage,
};

use super::translate_errors::account_problem;
use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

type Events = Rc<RefCell<Vec<ConnectAccountEvent>>>;

struct Fixture<'a> {
    view: Entity<ConnectAccountView>,
    events: Events,
    visual: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, state: AccountsState) -> Fixture<'_> {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Events::default();
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let decide = move |event, _: &mut App| sink.borrow_mut().push(event);
        let mut view = ConnectAccountView::new(decide, cx);
        view.show(Arc::new(state), cx);
        view
    });
    visual.simulate_accessibility_activation();
    visual.simulate_resize(size(px(700.0), px(900.0)));
    visual.run_until_parked();
    Fixture {
        view,
        events,
        visual,
    }
}

impl Fixture<'_> {
    fn click(&mut self, id: &'static str) {
        let bounds = self.visual.debug_bounds(id).expect(id);
        self.visual
            .simulate_click(bounds.center(), Modifiers::none());
        self.visual.run_until_parked();
    }

    fn shows(&mut self, id: &'static str) -> bool {
        self.visual.debug_bounds(id).is_some()
    }

    fn says(&mut self, text: &str) -> bool {
        self.visual.update(|window, _| window.refresh());
        self.visual.run_until_parked();
        let tree = self
            .visual
            .update(|window, _| window.debug_a11y_tree_json());
        tree.expect("accessibility").contains(text)
    }

    fn show(&mut self, state: AccountsState) {
        let state = Arc::new(state);
        self.view
            .update(self.visual, |view, cx| view.show(state, cx));
        self.visual.run_until_parked();
    }

    fn take_events(&self) -> Vec<ConnectAccountEvent> {
        self.events.take()
    }
}

fn key(provider: Provider, name: &str) -> AccountKey {
    AccountKey::new(provider, name)
}

fn profile(name: &str) -> AccountProfile {
    let mut profile = AccountProfile {
        username: name.to_owned(),
        title: Some("GM".to_owned()),
        ..AccountProfile::default()
    };
    profile.ratings.blitz = Some(2900);
    profile
}

fn add(state: &mut AccountsState, session: AccountSession) {
    let number = state.begin_contact(Contact::LookingUp(session.key()));
    assert!(state.finish_contact(number, Ok(session)));
}

fn signed_in(storage: TokenStorage) -> AccountsState {
    let mut state = AccountsState::default();
    let token = Some(AccessToken::new("secret-token"));
    let session = AccountSession::new(Provider::Lichess, profile("Alice"), token, storage);
    add(&mut state, session);
    state
}

fn games() -> AccountGames {
    AccountGames {
        database: "/alice.duckdb".into(),
        until: None,
    }
}

#[gpui::test]
fn an_account_is_added_by_signing_in_or_by_name(cx: &mut TestAppContext) {
    let mut page = open(cx, AccountsState::default());
    assert!(page.says("No accounts yet"));
    page.click("accounts-sign-in");
    assert_eq!(page.take_events(), [ConnectAccountEvent::SignIn(None)]);
    page.click("accounts-add-lichess");
    page.click("accounts-name");
    page.visual.simulate_keystrokes("enter");
    assert_eq!(page.take_events(), [], "there is no name yet");
    page.visual.simulate_input(" Alice ");
    page.click("accounts-add-lichess");
    page.click("accounts-add-chess-com");
    page.click("accounts-name");
    page.visual.simulate_keystrokes("enter");
    let [lichess, chess_com] = [Provider::Lichess, Provider::ChessCom]
        .map(|provider| ConnectAccountEvent::LookUp(key(provider, "Alice")));
    assert_eq!(page.take_events(), [lichess.clone(), chess_com, lichess]);
}

#[gpui::test]
fn the_name_stays_until_the_account_is_on_the_list(cx: &mut TestAppContext) {
    let mut page = open(cx, AccountsState::default());
    page.click("accounts-name");
    page.visual.simulate_input("Alice");
    let mut state = AccountsState::default();
    let number = state.begin_contact(Contact::LookingUp(key(Provider::Lichess, "Alice")));
    page.show(state.clone());
    assert!(page.says("Looking for Alice on Lichess…"));
    assert!(!page.shows("accounts-add-lichess"));
    assert!(!page.shows("accounts-copy-link"));
    page.click("accounts-cancel");
    assert_eq!(page.take_events(), [ConnectAccountEvent::CancelContact]);

    state.finish_contact(number, Err(AccountError::UnknownPlayer));
    page.show(state.clone());
    assert!(page.says("There is no player with this name."));
    let name = |page: &mut Fixture<'_>| {
        page.view
            .update(page.visual, |view, cx| view.name.read(cx).text())
    };
    assert_eq!(name(&mut page), "Alice");
    add(
        &mut state,
        AccountSession::public(Provider::Lichess, profile("Alice")),
    );
    page.show(state);
    assert_eq!(name(&mut page), "");
    assert!(page.says("GM Alice, Lichess, Blitz 2900"));
    assert!(!page.says("No accounts yet"));
}

#[gpui::test]
fn the_sign_in_page_can_be_opened_again_or_copied(cx: &mut TestAppContext) {
    let mut state = AccountsState::default();
    let url = "https://lichess.org/oauth?state=1".to_owned();
    state.begin_contact(Contact::SigningIn { url: url.clone() });
    let mut page = open(cx, state);
    assert!(page.says("Allow access in your browser"));
    page.click("accounts-copy-link");
    let copied = page.visual.read_from_clipboard().expect("copied");
    assert_eq!(copied.text(), Some(url.clone()));
    page.click("accounts-open-page");
    assert_eq!(page.visual.opened_url(), Some(url));
    page.click("accounts-cancel");
    assert_eq!(page.take_events(), [ConnectAccountEvent::CancelContact]);
}

#[gpui::test]
fn an_account_offers_what_is_possible_now(cx: &mut TestAppContext) {
    let alice = key(Provider::Lichess, "Alice");
    let mut state = signed_in(TokenStorage::Persisted);
    add(
        &mut state,
        AccountSession::public(Provider::ChessCom, profile("Bob")),
    );
    let mut page = open(cx, state.clone());
    assert!(page.says("GM Alice, Lichess · signed in, Blitz 2900"));
    assert!(!page.shows("account-show-0"), "nothing was loaded yet");
    assert!(!page.shows("account-status-0"));
    assert!(!page.shows("account-sign-in-1") && !page.shows("account-sign-out-1"));
    for button in ["account-load-0", "account-sign-out-0", "account-remove-0"] {
        page.click(button);
    }
    assert_eq!(
        page.take_events(),
        [
            ConnectAccountEvent::LoadGames(alice.clone()),
            ConnectAccountEvent::SignOut(alice.clone()),
            ConnectAccountEvent::Remove(alice.clone()),
        ]
    );
    state.end_session(&alice);
    page.show(state.clone());
    page.click("account-sign-in-0");
    let sign_in = ConnectAccountEvent::SignIn(Some("Alice".to_owned()));
    assert_eq!(page.take_events(), [sign_in]);
    state.begin_contact(Contact::LookingUp(key(Provider::Lichess, "Carol")));
    page.show(state);
    page.click("account-sign-in-0");
    assert_eq!(page.take_events(), [], "one contact at a time");
}

#[gpui::test]
fn a_sign_in_that_will_be_forgotten_says_so(cx: &mut TestAppContext) {
    let mut page = open(cx, signed_in(TokenStorage::SessionOnly));
    assert!(page.says("signed in until you quit"));
    assert!(!page.says("secret-token"));
}

#[gpui::test]
fn a_download_shows_how_far_it_is(cx: &mut TestAppContext) {
    let alice = key(Provider::Lichess, "Alice");
    let mut state = signed_in(TokenStorage::Persisted);
    add(
        &mut state,
        AccountSession::public(Provider::ChessCom, profile("Bob")),
    );
    state.begin_download(&alice);
    let mut page = open(cx, state.clone());
    assert!(page.says("Loading: 0 games received…"));
    state.count_received(1);
    page.show(state.clone());
    assert!(page.says("Loading: 1 game received…"));
    assert!(!page.shows("account-status-1"));
    page.click("account-load-1");
    assert_eq!(page.take_events(), [], "one download at a time");
    page.click("account-stop-0");
    assert_eq!(page.take_events(), [ConnectAccountEvent::StopLoading]);
    state.begin_storing();
    page.show(state.clone());
    assert!(page.says("Saving 1 game in the database…"));
    page.click("account-stop-0");
    assert_eq!(page.take_events(), [], "it is almost done");
}

#[gpui::test]
fn a_download_tells_how_it_ended(cx: &mut TestAppContext) {
    let alice = key(Provider::Lichess, "Alice");
    let mut state = signed_in(TokenStorage::Persisted);
    let mut page = open(cx, state.clone());
    state.begin_download(&alice);
    let stopped = AccountError::Request(RequestError::Cancelled);
    state.finish_download(1, Some(games()), Some(stopped));
    page.show(state.clone());
    assert!(page.says("1 new game loaded."));
    assert!(!page.shows("account-problem-0"), "the user stopped it");
    page.click("account-show-0");
    let show = ConnectAccountEvent::ShowGames(alice.clone());
    assert_eq!(page.take_events(), [show]);
    page.click("account-profile-0");
    let profile = ConnectAccountEvent::ShowProfile(alice.clone());
    assert_eq!(page.take_events(), [profile]);

    state.begin_download(&alice);
    state.finish_download(0, None, None);
    page.show(state.clone());
    assert!(page.says("No new games."));
    state.begin_download(&alice);
    state.finish_download(20, Some(games()), Some(RequestError::Offline.into()));
    page.show(state);
    assert!(page.says("20 new games loaded."));
    assert!(page.shows("account-problem-0"));
}

#[gpui::test]
fn a_narrow_page_keeps_room_for_the_name(cx: &mut TestAppContext) {
    let page = open(cx, AccountsState::default());
    page.visual.simulate_resize(size(px(330.0), px(900.0)));
    page.visual.run_until_parked();
    let name = page.visual.debug_bounds("accounts-name").expect("name");
    assert!(name.size.width > px(150.0), "{name:?}");
}

#[gpui::test]
fn the_page_speaks_the_chosen_language(cx: &mut TestAppContext) {
    let mut page = open(cx, AccountsState::default());
    page.visual.update(|_, cx| Language::German.apply(cx));
    assert!(page.says("Bei Lichess anmelden"));
    assert!(page.says("Spielername"));
    assert!(!page.says("Player name"));
}

#[test]
fn every_failure_has_its_own_words() {
    let errors = [
        AccountError::InvalidUsername,
        AccountError::UnknownPlayer,
        AccountError::SignedOut,
        AccountError::Denied,
        AccountError::CallbackUnavailable,
        AccountError::KeyStore,
        AccountError::Storage,
        AccountError::GameTooLarge,
        AccountError::Request(RequestError::Offline),
    ];
    for language in [Language::English, Language::German] {
        let messages: std::collections::BTreeSet<_> = errors
            .iter()
            .map(|error| account_problem(language, error).message)
            .collect();
        assert_eq!(messages.len(), errors.len());
    }
}
