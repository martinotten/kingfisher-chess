//! The remembered accounts; secrets stay in the system key store.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::parse_account::AccountProfile;
use super::port::{AccountKey, DownloadCursor, Provider};
use crate::locate_game::{deserialize_path, serialize_path};
use crate::remember_choice::{Choice, ChoiceStore, StoreError};

/// Key under which the accounts are stored.
pub const ACCOUNTS_KEY: &str = "connect_account.accounts";

/// The database that receives the games of an account and how far it got.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountGames {
    /// The database file.
    #[serde(
        serialize_with = "serialize_path",
        deserialize_with = "deserialize_path"
    )]
    pub database: PathBuf,
    /// The last game in it, when the server told its time.
    pub until: Option<DownloadCursor>,
}

/// One account on the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownAccount {
    provider: Provider,
    profile: AccountProfile,
    signed_in: bool,
    games: Option<AccountGames>,
}

impl KnownAccount {
    /// The server and name of the account.
    pub fn key(&self) -> AccountKey {
        AccountKey::new(self.provider, self.profile.username.clone())
    }

    /// The server of the account.
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// Name and ratings as last seen.
    pub fn profile(&self) -> &AccountProfile {
        &self.profile
    }

    /// Whether the key store should hold a token for it.
    pub fn signed_in(&self) -> bool {
        self.signed_in
    }

    /// Where its games are, once some were loaded.
    pub fn games(&self) -> Option<&AccountGames> {
        self.games.as_ref()
    }
}

/// All accounts in the order they were added.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KnownAccounts(Vec<KnownAccount>);

impl KnownAccounts {
    /// Reads the accounts. The flag is true when an unreadable list was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        choice().read(store)
    }

    /// Stores the accounts.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        choice().write(store, self)
    }

    /// The accounts in the order they were added.
    pub fn list(&self) -> &[KnownAccount] {
        &self.0
    }

    /// The account with this server and name.
    pub fn find(&self, key: &AccountKey) -> Option<&KnownAccount> {
        self.0.iter().find(|known| known.key().is_same(key))
    }

    fn change(&mut self, key: &AccountKey, change: impl FnOnce(&mut KnownAccount)) {
        if let Some(known) = self.0.iter_mut().find(|known| known.key().is_same(key)) {
            change(known);
        }
    }

    /// Adds an account or renews its name and ratings.
    pub(super) fn remember(&mut self, provider: Provider, profile: AccountProfile) {
        let key = AccountKey::new(provider, profile.username.clone());
        if self.find(&key).is_none() {
            self.0.push(KnownAccount {
                provider,
                profile,
                signed_in: false,
                games: None,
            });
        } else {
            self.change(&key, |known| known.profile = profile);
        }
    }

    pub(super) fn set_signed_in(&mut self, key: &AccountKey, signed_in: bool) {
        self.change(key, |known| known.signed_in = signed_in);
    }

    pub(super) fn set_games(&mut self, key: &AccountKey, games: AccountGames) {
        self.change(key, |known| known.games = Some(games));
    }

    pub(super) fn forget(&mut self, key: &AccountKey) {
        self.0.retain(|known| !known.key().is_same(key));
    }

    /// Follows a database that was renamed to `renamed` or removed.
    pub(super) fn move_database(&mut self, database: &Path, renamed: Option<&Path>) {
        for known in &mut self.0 {
            let affected = known.games.take_if(|games| games.database == database);
            if let (Some(games), Some(renamed)) = (affected, renamed) {
                let database = renamed.to_path_buf();
                known.games = Some(AccountGames { database, ..games });
            }
        }
    }
}

fn choice() -> Choice<KnownAccounts> {
    Choice::new(ACCOUNTS_KEY, |accounts: &KnownAccounts| {
        let named = |known: &KnownAccount| !known.profile.username.is_empty();
        accounts.0.iter().all(named)
    })
}
