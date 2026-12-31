//! Window-independent state of the accounts: the list, one contact and one download.

use std::path::Path;

use super::error::AccountError;
use super::port::{AccessToken, AccountKey, Provider, TokenStorage};
use super::remember_accounts::{AccountGames, KnownAccount, KnownAccounts};
use super::{AccountProfile, AccountSession};

/// What is being arranged with a server; one thing at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contact {
    /// Waiting until the user allows access on this page of Lichess.
    SigningIn {
        /// Address of the page.
        url: String,
    },
    /// Looking for a player.
    LookingUp(AccountKey),
}

/// How far a download is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadPhase {
    /// Games arrive from the server.
    Receiving,
    /// The received games go into the database.
    Storing,
}

/// The running download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    /// Whose games.
    pub account: AccountKey,
    /// Games received so far.
    pub games: usize,
    /// What happens to them now.
    pub phase: DownloadPhase,
}

/// How the last download ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadResult {
    /// Whose games.
    pub account: AccountKey,
    /// Games that were not in the database before.
    pub new_games: u64,
    /// Why there may be more games on the server.
    pub error: Option<AccountError>,
}

/// Everything the accounts page shows.
#[derive(Clone, Debug, Default)]
pub struct AccountsState {
    known: KnownAccounts,
    sessions: Vec<AccountSession>,
    contact: Option<Contact>,
    contact_number: u64,
    contact_error: Option<AccountError>,
    download: Option<Download>,
    result: Option<DownloadResult>,
}

impl AccountsState {
    /// Starts with the remembered accounts.
    pub fn new(known: KnownAccounts) -> Self {
        Self {
            known,
            ..Self::default()
        }
    }

    /// The accounts on the list.
    pub fn known(&self) -> &KnownAccounts {
        &self.known
    }

    /// What is being arranged with a server.
    pub fn contact(&self) -> Option<&Contact> {
        self.contact.as_ref()
    }

    /// Why the last contact failed.
    pub fn contact_error(&self) -> Option<&AccountError> {
        self.contact_error.as_ref()
    }

    /// The running download.
    pub fn download(&self) -> Option<&Download> {
        self.download.as_ref()
    }

    /// How the last download of `account` ended.
    pub fn result(&self, account: &AccountKey) -> Option<&DownloadResult> {
        self.result.as_ref().filter(|r| r.account.is_same(account))
    }

    /// Whether the sign-in of `account` ends together with the program.
    pub fn forgets_sign_in(&self, account: &AccountKey) -> bool {
        self.find_session(account)
            .is_some_and(|session| session.storage == TokenStorage::SessionOnly)
    }

    /// A token for questions that Lichess answers only to signed-in users.
    pub fn lichess_token(&self) -> Option<&AccessToken> {
        self.sessions.iter().find_map(AccountSession::token)
    }

    fn find_session(&self, account: &AccountKey) -> Option<&AccountSession> {
        let same = |session: &&AccountSession| session.key().is_same(account);
        self.sessions.iter().find(same)
    }

    /// The open session of a known account, or one without a token.
    pub fn session(&self, account: &AccountKey) -> Option<AccountSession> {
        let known = self.known.find(account)?;
        let open = self.find_session(account).cloned();
        let public = || AccountSession::public(known.provider(), known.profile().clone());
        Some(open.unwrap_or_else(public))
    }

    /// Starts a contact in place of the last one; its number belongs to the answer.
    pub fn begin_contact(&mut self, contact: Contact) -> u64 {
        self.contact_number += 1;
        self.contact = Some(contact);
        self.contact_error = None;
        self.contact_number
    }

    /// Takes the answer of contact `number`; answers to earlier ones do not count.
    pub fn finish_contact(
        &mut self,
        number: u64,
        answer: Result<AccountSession, AccountError>,
    ) -> bool {
        if number != self.contact_number || self.contact.is_none() {
            return false;
        }
        self.contact = None;
        match answer {
            Ok(session) => self.add(session),
            Err(error) => self.contact_error = Some(error),
        }
        true
    }

    /// Refuses a contact before it began.
    pub fn refuse_contact(&mut self, error: AccountError) {
        self.cancel_contact();
        self.contact_error = Some(error);
    }

    /// Stops waiting for a server.
    pub fn cancel_contact(&mut self) {
        self.contact = None;
        self.contact_error = None;
    }

    fn add(&mut self, session: AccountSession) {
        let key = session.key();
        self.known
            .remember(session.provider, session.profile.clone());
        if session.token.is_some() {
            self.known.set_signed_in(&key, true);
            self.sessions.retain(|open| !open.key().is_same(&key));
            self.sessions.push(session);
        }
    }

    /// Takes the token the key store held for `account`, or notes that it is gone.
    pub fn take_stored_token(&mut self, account: &AccountKey, token: Option<AccessToken>) {
        let Some(known) = self.known.find(account).filter(|known| known.signed_in()) else {
            return;
        };
        if token.is_none() {
            self.end_session(account);
        } else if self.find_session(account).is_none() {
            let storage = TokenStorage::Persisted;
            let profile = known.profile().clone();
            let session = AccountSession::new(known.provider(), profile, token, storage);
            self.sessions.push(session);
        }
    }

    /// The accounts whose tokens the key store should hold.
    pub fn stored_sessions(&self) -> Vec<AccountKey> {
        let signed_in = self.known.list().iter().filter(|known| known.signed_in());
        signed_in.map(KnownAccount::key).collect()
    }

    /// The account is no longer signed in; it stays on the list.
    pub fn end_session(&mut self, account: &AccountKey) {
        self.known.set_signed_in(account, false);
        self.sessions
            .retain(|session| !session.key().is_same(account));
    }

    /// The server refuses the token used for questions.
    pub fn reject_lichess_token(&mut self) {
        let user = self.sessions.iter().find(|session| session.token.is_some());
        if let Some(key) = user.map(AccountSession::key) {
            self.end_session(&key);
        }
    }

    /// Takes the account off the list; its games stay where they are.
    pub fn forget(&mut self, account: &AccountKey) {
        self.end_session(account);
        self.known.forget(account);
    }

    /// Follows a database that was renamed to `renamed` or removed.
    pub fn move_database(&mut self, database: &Path, renamed: Option<&Path>) {
        self.known.move_database(database, renamed);
    }

    /// Starts the download for a known account unless one is running.
    pub fn begin_download(&mut self, account: &AccountKey) -> Option<AccountSession> {
        if self.download.is_some() {
            return None;
        }
        let session = self.session(account)?;
        self.result = None;
        self.download = Some(Download {
            account: session.key(),
            games: 0,
            phase: DownloadPhase::Receiving,
        });
        Some(session)
    }

    /// Counts the games received so far.
    pub fn count_received(&mut self, games: usize) {
        if let Some(download) = &mut self.download {
            download.games = games;
        }
    }

    /// Nothing more arrives; the games go into the database now.
    pub fn begin_storing(&mut self) {
        if let Some(download) = &mut self.download {
            download.phase = DownloadPhase::Storing;
        }
    }

    /// Ends the download. `stored` tells where the received games are now.
    pub fn finish_download(
        &mut self,
        new_games: u64,
        stored: Option<AccountGames>,
        error: Option<AccountError>,
    ) {
        let Some(Download { account, .. }) = self.download.take() else {
            return;
        };
        if let Some(games) = stored {
            self.known.set_games(&account, games);
        }
        if error == Some(AccountError::SignedOut) {
            self.end_session(&account);
        }
        self.result = Some(DownloadResult {
            account,
            new_games,
            error,
        });
    }

    /// Renews name and ratings of an account.
    pub fn renew_profile(&mut self, provider: Provider, profile: AccountProfile) {
        self.known.remember(provider, profile);
    }
}

#[cfg(test)]
mod tests;
