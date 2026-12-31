#![allow(
    clippy::cognitive_complexity,
    reason = "each test follows an account or a download from its beginning to its end"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::*;
use crate::allow_network::RequestError;
use crate::connect_account::{
    ACCOUNTS_KEY, CountedGames, DownloadCursor, PgnSink, Ratings, Received,
};
use crate::remember_choice::{ChoiceStore as _, MemoryStore};

fn profile(username: &str) -> AccountProfile {
    AccountProfile {
        username: username.to_owned(),
        ..AccountProfile::default()
    }
}

fn lichess(username: &str) -> AccountKey {
    AccountKey::new(Provider::Lichess, username)
}

fn signed_in(username: &str, storage: TokenStorage) -> AccountSession {
    let token = Some(AccessToken::new(format!("token of {username}")));
    AccountSession::new(Provider::Lichess, profile(username), token, storage)
}

fn add(state: &mut AccountsState, session: AccountSession) {
    let number = state.begin_contact(Contact::LookingUp(session.key()));
    assert!(state.finish_contact(number, Ok(session)));
}

fn games(database: &str) -> AccountGames {
    AccountGames {
        database: PathBuf::from(database),
        until: Some(DownloadCursor::new(1000).with_game_id("last")),
    }
}

fn names(state: &AccountsState) -> Vec<String> {
    let list = state.known().list().iter();
    list.map(|known| known.profile().username.clone()).collect()
}

fn is_signed_in(state: &AccountsState, name: &str) -> bool {
    let known = state.known().find(&lichess(name)).expect("known");
    known.signed_in()
}

#[test]
fn a_player_is_listed_once_per_server_whatever_the_spelling() {
    let mut state = AccountsState::default();
    add(
        &mut state,
        AccountSession::public(Provider::Lichess, profile("Alice")),
    );
    add(
        &mut state,
        AccountSession::public(Provider::ChessCom, profile("alice")),
    );
    let mut renewed = profile("ALICE");
    renewed.ratings = Ratings {
        blitz: Some(2100),
        ..Ratings::default()
    };
    add(
        &mut state,
        AccountSession::public(Provider::Lichess, renewed.clone()),
    );
    assert_eq!(names(&state), ["ALICE", "alice"]);
    assert_eq!(state.known().list()[0].profile(), &renewed);
    renewed.ratings.blitz = Some(2200);
    state.renew_profile(Provider::Lichess, renewed.clone());
    assert_eq!(state.known().list()[0].profile(), &renewed);
    assert_eq!(state.known().list()[1].provider(), Provider::ChessCom);
}

#[test]
fn only_the_answer_to_the_last_contact_counts() {
    let mut state = AccountsState::default();
    let url = "https://lichess.org/oauth".to_owned();
    let first = state.begin_contact(Contact::SigningIn { url: url.clone() });
    assert_eq!(state.contact(), Some(&Contact::SigningIn { url }));
    let second = state.begin_contact(Contact::LookingUp(lichess("Bob")));
    let late = Ok(signed_in("Alice", TokenStorage::Persisted));
    assert!(!state.finish_contact(first, late.clone()));
    assert!(state.contact().is_some() && names(&state).is_empty());
    assert!(state.finish_contact(second, Err(AccountError::UnknownPlayer)));
    assert_eq!(state.contact(), None);
    assert_eq!(state.contact_error(), Some(&AccountError::UnknownPlayer));
    assert!(!state.finish_contact(second, late.clone()), "only once");

    let third = state.begin_contact(Contact::LookingUp(lichess("Bob")));
    assert_eq!(state.contact_error(), None, "a new attempt");
    state.cancel_contact();
    assert_eq!(state.contact(), None);
    assert!(!state.finish_contact(third, late), "nobody waits any more");
    assert!(names(&state).is_empty());
    state.begin_contact(Contact::LookingUp(lichess("Bob")));
    state.refuse_contact(AccountError::InvalidUsername);
    assert_eq!(state.contact(), None);
    assert_eq!(state.contact_error(), Some(&AccountError::InvalidUsername));
    state.cancel_contact();
    assert_eq!(state.contact_error(), None);
}

#[test]
fn a_sign_in_lasts_until_it_ends_or_is_refused() {
    let mut state = AccountsState::default();
    assert_eq!(state.lichess_token(), None);
    add(&mut state, signed_in("Alice", TokenStorage::SessionOnly));
    add(&mut state, signed_in("Bob", TokenStorage::Persisted));
    assert!(is_signed_in(&state, "Alice") && is_signed_in(&state, "Bob"));
    assert!(state.forgets_sign_in(&lichess("alice")));
    assert!(!state.forgets_sign_in(&lichess("Bob")));
    let token = state.lichess_token().map(AccessToken::secret);
    assert_eq!(token, Some("token of Alice"));
    state.reject_lichess_token();
    assert!(!is_signed_in(&state, "Alice") && is_signed_in(&state, "Bob"));
    let token = state.lichess_token().map(AccessToken::secret);
    assert_eq!(token, Some("token of Bob"));
    // Looked up again by name, the account stays signed in.
    add(
        &mut state,
        AccountSession::public(Provider::Lichess, profile("Bob")),
    );
    assert!(is_signed_in(&state, "Bob"));
    let session = state.session(&lichess("bob")).expect("known");
    assert!(session.token().is_some());
    state.end_session(&lichess("Bob"));
    assert_eq!(state.lichess_token(), None);
    let session = state.session(&lichess("Bob")).expect("still listed");
    assert_eq!(
        session,
        AccountSession::public(Provider::Lichess, profile("Bob"))
    );
    assert_eq!(state.session(&lichess("Nobody")), None);
    state.reject_lichess_token();
    assert_eq!(names(&state), ["Alice", "Bob"]);
}

#[test]
fn signing_in_again_replaces_the_token() {
    let mut state = AccountsState::default();
    add(&mut state, signed_in("Alice", TokenStorage::Persisted));
    let token = Some(AccessToken::new("newer"));
    let storage = TokenStorage::Persisted;
    let again = AccountSession::new(Provider::Lichess, profile("Alice"), token, storage);
    add(&mut state, again);
    assert_eq!(
        state.lichess_token().map(AccessToken::secret),
        Some("newer")
    );
    state.end_session(&lichess("Alice"));
    assert_eq!(state.lichess_token(), None, "the older one is gone, too");
}

#[test]
fn stored_tokens_are_taken_after_a_restart() {
    let mut state = AccountsState::default();
    for name in ["Alice", "Bob"] {
        add(&mut state, signed_in(name, TokenStorage::Persisted));
    }
    add(
        &mut state,
        AccountSession::public(Provider::ChessCom, profile("Carol")),
    );
    let store = MemoryStore::new();
    state.known().save(&store).expect("saved");
    let written = store.read(ACCOUNTS_KEY).expect("written");
    assert!(!written.contains("token of"), "{written}");

    let (known, replaced) = KnownAccounts::load(&store);
    assert!(!replaced);
    let mut state = AccountsState::new(known);
    assert_eq!(names(&state), ["Alice", "Bob", "Carol"]);
    assert_eq!(state.lichess_token(), None);
    assert_eq!(state.stored_sessions(), [lichess("Alice"), lichess("Bob")]);
    state.take_stored_token(&lichess("Alice"), None);
    assert!(!is_signed_in(&state, "Alice"), "the key store lost it");
    state.take_stored_token(&lichess("Bob"), Some(AccessToken::new("kept")));
    assert_eq!(state.lichess_token().map(AccessToken::secret), Some("kept"));
    assert!(!state.forgets_sign_in(&lichess("Bob")));
    state.take_stored_token(&lichess("Bob"), Some(AccessToken::new("late")));
    assert_eq!(state.lichess_token().map(AccessToken::secret), Some("kept"));
    let late = Some(AccessToken::new("late"));
    state.take_stored_token(&lichess("Alice"), late.clone());
    assert!(!is_signed_in(&state, "Alice"), "signed out meanwhile");
    state.forget(&lichess("Bob"));
    state.take_stored_token(&lichess("Bob"), late);
    assert_eq!((names(&state).len(), state.lichess_token()), (2, None));
}

#[test]
fn an_unreadable_list_is_replaced() {
    let store = MemoryStore::new();
    for broken in [
        "{",
        r#"[{"provider":"Lichess","profile":{"username":"","title":null,"ratings":{}},"signed_in":false,"games":null}]"#,
    ] {
        store.write(ACCOUNTS_KEY, broken).expect("written");
        assert_eq!(
            KnownAccounts::load(&store),
            (KnownAccounts::default(), true)
        );
    }
}

#[test]
fn one_download_runs_at_a_time_and_tells_how_it_ended() {
    let mut state = AccountsState::default();
    assert!(state.begin_download(&lichess("Alice")).is_none(), "unknown");
    assert_eq!(state.download(), None);
    add(&mut state, signed_in("Alice", TokenStorage::Persisted));
    add(
        &mut state,
        AccountSession::public(Provider::Lichess, profile("Bob")),
    );
    let session = state.begin_download(&lichess("alice")).expect("starts");
    assert!(session.token().is_some());
    assert!(state.begin_download(&lichess("Bob")).is_none());
    state.count_received(3);
    let mut running = Download {
        account: lichess("Alice"),
        games: 3,
        phase: DownloadPhase::Receiving,
    };
    assert_eq!(state.download(), Some(&running));
    state.begin_storing();
    running.phase = DownloadPhase::Storing;
    assert_eq!(state.download(), Some(&running));
    state.finish_download(2, Some(games("/a.duckdb")), None);
    assert_eq!(state.download(), None);
    let result = state.result(&lichess("ALICE")).expect("told");
    assert_eq!((result.new_games, &result.error), (2, &None));
    assert_eq!(state.result(&lichess("Bob")), None);
    let known = state.known().find(&lichess("Alice")).expect("known");
    assert_eq!(known.games(), Some(&games("/a.duckdb")));

    // A failure keeps what was stored before.
    assert!(state.begin_download(&lichess("Alice")).is_some());
    assert_eq!(state.result(&lichess("Alice")), None);
    state.finish_download(0, None, Some(RequestError::Offline.into()));
    let result = state.result(&lichess("Alice")).expect("told");
    assert_eq!(result.error, Some(RequestError::Offline.into()));
    assert!(is_signed_in(&state, "Alice"));
    let known = state.known().find(&lichess("Alice")).expect("known");
    assert_eq!(known.games(), Some(&games("/a.duckdb")));
    state.begin_download(&lichess("Alice"));
    state.finish_download(0, None, Some(AccountError::SignedOut));
    assert!(!is_signed_in(&state, "Alice"));
    state.count_received(9);
    state.begin_storing();
    state.finish_download(9, None, None);
    let result = state.result(&lichess("Alice")).expect("told");
    assert_eq!(result.new_games, 0, "nothing was running");
}

#[test]
fn a_removed_account_can_finish_its_download_without_coming_back() {
    let mut state = AccountsState::default();
    add(
        &mut state,
        AccountSession::public(Provider::Lichess, profile("Alice")),
    );
    state.begin_download(&lichess("Alice"));
    state.forget(&lichess("Alice"));
    state.finish_download(1, Some(games("/a.duckdb")), None);
    assert!(names(&state).is_empty());
}

#[test]
fn an_account_follows_its_database() {
    let mut state = AccountsState::default();
    for (name, database) in [("Alice", "/a.duckdb"), ("Bob", "/b.duckdb")] {
        add(
            &mut state,
            AccountSession::public(Provider::Lichess, profile(name)),
        );
        state.begin_download(&lichess(name));
        state.finish_download(1, Some(games(database)), None);
    }
    let of = |state: &AccountsState, name: &str| {
        let known = state.known().find(&lichess(name)).expect("known");
        known.games().cloned()
    };
    let (old, new) = (PathBuf::from("/a.duckdb"), PathBuf::from("/new.duckdb"));
    state.move_database(&old, Some(&new));
    assert_eq!(of(&state, "Alice"), Some(games("/new.duckdb")));
    assert_eq!(of(&state, "Bob"), Some(games("/b.duckdb")));
    state.move_database(&new, None);
    assert_eq!(of(&state, "Alice"), None, "the next download starts anew");
    assert_eq!(of(&state, "Bob"), Some(games("/b.duckdb")));
}

struct Target(Option<AccountError>);

impl PgnSink for Target {
    fn write(&self, _: &[u8]) -> Result<(), AccountError> {
        self.0.clone().map_or(Ok(()), Err)
    }

    fn checkpoint(&self, _: DownloadCursor) -> Result<(), AccountError> {
        self.0.clone().map_or(Ok(()), Err)
    }
}

#[test]
fn only_games_that_were_written_count() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let tell = Arc::clone(&told);
    let note = move |games| tell.lock().expect("lock").push(games);
    let counted = CountedGames::new(Arc::new(Target(None)), note);
    assert_eq!(counted.received(), Received::default());
    let cursor = DownloadCursor::new(5).with_game_id("a");
    counted.write(b"1. e4 *").expect("written");
    counted.checkpoint(cursor.clone()).expect("noted");
    counted.write(b"1. d4 *").expect("written");
    let received = Received {
        games: 2,
        until: Some(cursor.clone()),
    };
    assert_eq!(counted.received(), received);
    assert_eq!(*told.lock().expect("lock"), [1, 2]);

    let full = Arc::new(Target(Some(AccountError::Storage)));
    let counted = CountedGames::new(full, |_| panic!("nothing was written"));
    assert_eq!(counted.write(b"1. e4 *"), Err(AccountError::Storage));
    assert_eq!(counted.checkpoint(cursor), Err(AccountError::Storage));
    assert_eq!(counted.received(), Received::default());
}
