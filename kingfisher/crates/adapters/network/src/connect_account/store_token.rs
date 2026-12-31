//! System key store backed token vault.

use std::fmt;

#[cfg(test)]
use std::sync::Arc;

use futures_util::future::BoxFuture;
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountKey, TokenStorage, TokenVault,
};
use tokio::runtime::Handle;

use crate::allow_network::run_inside;

/// Name under which the system key store lists the tokens.
const SERVICE: &str = "io.github.martinotten.kingfisher-chess.accounts";

#[cfg(test)]
type EntryFactory = dyn Fn(&AccountKey) -> Result<keyring::Entry, keyring::Error> + Send + Sync;

/// Stores account tokens in the system key store.
#[derive(Clone)]
pub struct KeyringVault {
    runtime: Option<Handle>,
    #[cfg(test)]
    test_entry: Option<Arc<EntryFactory>>,
}

impl KeyringVault {
    /// Creates a vault for the accounts of this program.
    pub fn new() -> Self {
        Self {
            runtime: None,
            #[cfg(test)]
            test_entry: None,
        }
    }

    /// Asks the key store on `runtime`, for callers that wait outside of it.
    pub fn on_runtime(mut self, runtime: Handle) -> Self {
        self.runtime = Some(runtime);
        self
    }

    async fn ask<T: Send + 'static>(
        self,
        question: impl FnOnce(&Self) -> T + Send + 'static,
    ) -> Result<T, AccountError> {
        let runtime = self.runtime.clone();
        let asking = async { tokio::task::spawn_blocking(move || question(&self)).await };
        let answer = run_inside(runtime.as_ref(), asking).await;
        answer.map_err(|_| AccountError::KeyStore)
    }

    #[cfg(test)]
    pub(crate) fn with_entry_factory<F>(factory: F) -> Self
    where
        F: Fn(&AccountKey) -> Result<keyring::Entry, keyring::Error> + Send + Sync + 'static,
    {
        Self {
            runtime: None,
            test_entry: Some(Arc::new(factory)),
        }
    }

    fn entry(&self, key: &AccountKey) -> Result<keyring::Entry, keyring::Error> {
        #[cfg(test)]
        if let Some(factory) = &self.test_entry {
            return factory(key);
        }
        keyring::Entry::new(SERVICE, &key.storage_key())
    }
}

impl Default for KeyringVault {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for KeyringVault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("KeyringVault")
    }
}

impl TokenVault for KeyringVault {
    fn save(
        &self,
        key: AccountKey,
        token: AccessToken,
    ) -> BoxFuture<'static, Result<TokenStorage, AccountError>> {
        let store = move |vault: &Self| store_token(vault.entry(&key), &token);
        Box::pin(self.clone().ask(store))
    }

    fn load(
        &self,
        key: AccountKey,
    ) -> BoxFuture<'static, Result<Option<AccessToken>, AccountError>> {
        let vault = self.clone();
        Box::pin(async move {
            vault
                .ask(move |vault| load_token(vault.entry(&key)))
                .await?
        })
    }

    fn delete(&self, key: AccountKey) -> BoxFuture<'static, Result<(), AccountError>> {
        let vault = self.clone();
        Box::pin(async move {
            vault
                .ask(move |vault| delete_token(vault.entry(&key)))
                .await?
        })
    }
}

pub(crate) fn store_token(
    entry: Result<keyring::Entry, keyring::Error>,
    token: &AccessToken,
) -> TokenStorage {
    let stored = entry
        .ok()
        .is_some_and(|entry| entry.set_password(token.secret()).is_ok());
    if stored {
        TokenStorage::Persisted
    } else {
        TokenStorage::SessionOnly
    }
}

pub(crate) fn load_token(
    entry: Result<keyring::Entry, keyring::Error>,
) -> Result<Option<AccessToken>, AccountError> {
    let entry = entry.map_err(|_| AccountError::KeyStore)?;
    match entry.get_password() {
        Ok(password) => Ok(Some(AccessToken::new(password))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(AccountError::KeyStore),
    }
}

pub(crate) fn delete_token(
    entry: Result<keyring::Entry, keyring::Error>,
) -> Result<(), AccountError> {
    let entry = entry.map_err(|_| AccountError::KeyStore)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(AccountError::KeyStore),
    }
}
