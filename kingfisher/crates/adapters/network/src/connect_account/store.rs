//! System key store backed token vault.

use std::fmt;

#[cfg(test)]
use std::sync::Arc;

use futures_util::future::BoxFuture;
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountKey, TokenStorage, TokenVault,
};

/// Default keyring service used for account tokens.
pub const DEFAULT_SERVICE: &str = "io.github.martinotten.kingfisher-chess.accounts";

#[cfg(test)]
type EntryFactory = dyn Fn(&AccountKey) -> Option<keyring::Entry> + Send + Sync;

/// Stores account tokens in the system key store.
#[derive(Clone)]
pub struct KeyringVault {
    service: String,
    #[cfg(test)]
    test_entry: Option<Arc<EntryFactory>>,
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
            #[cfg(test)]
            test_entry: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_entry_factory<F>(service: &str, factory: F) -> Self
    where
        F: Fn(&AccountKey) -> Option<keyring::Entry> + Send + Sync + 'static,
    {
        Self {
            service: service.to_owned(),
            test_entry: Some(Arc::new(factory)),
        }
    }

    /// Returns the keyring service name.
    pub fn service(&self) -> &str {
        &self.service
    }

    fn entry(&self, key: &AccountKey) -> Option<keyring::Entry> {
        #[cfg(test)]
        if let Some(factory) = &self.test_entry {
            return factory(key);
        }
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
    fn save(
        &self,
        key: AccountKey,
        token: AccessToken,
    ) -> BoxFuture<'static, Result<TokenStorage, AccountError>> {
        let vault = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || store_token(vault.entry(&key), &token))
                .await
                .map_err(|_| AccountError::Storage)
        })
    }

    fn load(
        &self,
        key: AccountKey,
    ) -> BoxFuture<'static, Result<Option<AccessToken>, AccountError>> {
        let vault = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || load_token(vault.entry(&key)))
                .await
                .map_err(|_| AccountError::Storage)
        })
    }

    fn delete(&self, key: AccountKey) -> BoxFuture<'static, Result<(), AccountError>> {
        let vault = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || delete_token(vault.entry(&key)))
                .await
                .map_err(|_| AccountError::Storage)
        })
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
