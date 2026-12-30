//! System key store backed token vault.

use std::fmt;

use kingfisher_app::connect_account::{AccessToken, AccountKey, TokenStorage, TokenVault};

/// Default keyring service used for account tokens.
pub const DEFAULT_SERVICE: &str = "io.github.martinotten.kingfisher-chess.accounts";

/// Stores account tokens in the system key store.
#[derive(Clone)]
pub struct KeyringVault {
    service: String,
}

impl KeyringVault {
    /// Creates a vault using the default service name.
    pub fn new() -> Self {
        Self::with_service(DEFAULT_SERVICE)
    }

    /// Creates a vault using a custom service name.
    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    /// Returns the keyring service name.
    pub fn service(&self) -> &str {
        &self.service
    }

    fn entry(&self, key: &AccountKey) -> Option<keyring::Entry> {
        keyring::Entry::new(&self.service, &key.storage_key()).ok()
    }
}

impl Default for KeyringVault {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for KeyringVault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeyringVault")
            .field("service", &self.service)
            .finish()
    }
}

impl TokenVault for KeyringVault {
    fn save(&self, key: &AccountKey, token: &AccessToken) -> TokenStorage {
        store_token(self.entry(key), token)
    }

    fn load(&self, key: &AccountKey) -> Option<AccessToken> {
        load_token(self.entry(key))
    }

    fn delete(&self, key: &AccountKey) {
        delete_token(self.entry(key));
    }
}

pub(crate) fn store_token(entry: Option<keyring::Entry>, token: &AccessToken) -> TokenStorage {
    let stored = entry.is_some_and(|entry| entry.set_password(token.secret()).is_ok());
    if stored {
        TokenStorage::Persisted
    } else {
        TokenStorage::SessionOnly
    }
}

pub(crate) fn load_token(entry: Option<keyring::Entry>) -> Option<AccessToken> {
    let password = entry?.get_password().ok()?;
    Some(AccessToken::new(password))
}

pub(crate) fn delete_token(entry: Option<keyring::Entry>) {
    if let Some(entry) = entry {
        drop(entry.delete_credential());
    }
}
