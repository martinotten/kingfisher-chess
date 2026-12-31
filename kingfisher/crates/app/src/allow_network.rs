//! Shared network permission: without it no request leaves the computer.
//!
//! The permission is stored under `allow_network.enabled` through
//! [`remember_choice`](crate::remember_choice). A missing value keeps the
//! default (allowed), while a stored value that cannot be read denies access.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

/// Why a network request failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    /// Network access is disabled.
    #[error("network access is disabled")]
    NotAllowed,
    /// The server could not be reached.
    #[error("the server could not be reached")]
    Offline,
    /// The request timed out.
    #[error("the request timed out")]
    TimedOut,
    /// The server asked the client to slow down.
    #[error("the server rate limited the request")]
    RateLimited {
        /// Delay requested by the server, when it sent one.
        retry_after: Option<std::time::Duration>,
    },
    /// The server answered with a non-success status.
    #[error("unexpected HTTP status {0}")]
    Status(u16),
    /// The response was larger than the allowed limit.
    #[error("the response is too large")]
    TooLarge,
    /// The request was cancelled.
    #[error("the request was cancelled")]
    Cancelled,
    /// The request or redirect could not be understood.
    #[error("the request or response is malformed")]
    Malformed,
}

/// Key under which the permission is stored.
pub const PERMISSION_KEY: &str = "allow_network.enabled";

/// Whether network requests are allowed, observable by running requests.
#[derive(Clone)]
pub struct NetworkPermission {
    sender: Arc<watch::Sender<bool>>,
}

impl NetworkPermission {
    /// Creates a permission with the given initial state.
    pub fn new(enabled: bool) -> Self {
        let (sender, _) = watch::channel(enabled);
        Self {
            sender: Arc::new(sender),
        }
    }

    /// Returns whether network access is currently allowed.
    pub fn enabled(&self) -> bool {
        *self.sender.borrow()
    }

    /// Allows or denies network access and notifies all observers.
    pub fn set(&self, enabled: bool) {
        self.sender.send_replace(enabled);
    }

    /// Creates an observer that wakes when the state changes.
    pub fn watch(&self) -> PermissionWatch {
        PermissionWatch {
            receiver: self.sender.subscribe(),
        }
    }

    /// Loads the stored permission. Returns whether an unreadable value was
    /// replaced; such a value denies access instead of using the default.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (stored, replaced) = choice().read(store);
        let enabled = !replaced && stored.0;
        (Self::new(enabled), replaced)
    }

    /// Stores the current state through the remembered-choice store.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_enabled(store, self.enabled())
    }
}

/// Stores one permission snapshot so queued writes keep their own value.
///
/// # Errors
///
/// Returns a [`StoreError`] when the store refuses the write.
pub fn save_enabled(store: &dyn ChoiceStore, enabled: bool) -> Result<(), StoreError> {
    choice().write(store, &Enabled(enabled))
}

fn choice() -> Choice<Enabled> {
    Choice::new(PERMISSION_KEY, |_| true)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
struct Enabled(bool);

impl Default for Enabled {
    fn default() -> Self {
        Self(true)
    }
}

impl PartialEq for Enabled {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Default for NetworkPermission {
    fn default() -> Self {
        Self::new(true)
    }
}

/// One observer of a [`NetworkPermission`].
pub struct PermissionWatch {
    receiver: watch::Receiver<bool>,
}

impl PermissionWatch {
    /// Returns whether network access is currently allowed.
    pub fn enabled(&self) -> bool {
        *self.receiver.borrow()
    }

    /// Waits for the next state change and returns the new state.
    pub async fn changed(&mut self) -> bool {
        if self.receiver.changed().await.is_err() {
            return false;
        }
        *self.receiver.borrow_and_update()
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::disallowed_methods,
        clippy::disallowed_types,
        reason = "tests create a Tokio runtime; production runtimes belong to desktop"
    )]

    use super::*;
    use crate::remember_choice::MemoryStore;

    #[test]
    fn default_permission_allows_and_missing_store_value_allows() {
        assert!(NetworkPermission::default().enabled());
        let store = MemoryStore::new();
        let (permission, replaced) = NetworkPermission::load(&store);
        assert!(permission.enabled());
        assert!(!replaced);
    }

    #[test]
    fn stored_values_round_trip() {
        let store = MemoryStore::new();
        let permission = NetworkPermission::new(false);
        permission.save(&store).unwrap();
        assert_eq!(store.read(PERMISSION_KEY).as_deref(), Some("false"));
        let (loaded, replaced) = NetworkPermission::load(&store);
        assert!(!loaded.enabled());
        assert!(!replaced);
        loaded.set(true);
        loaded.save(&store).unwrap();
        assert_eq!(store.read(PERMISSION_KEY).as_deref(), Some("true"));
        assert!(NetworkPermission::load(&store).0.enabled());
    }

    #[test]
    fn unreadable_stored_value_denies_access_and_is_flagged() {
        for raw in ["{", "null", "42", "\"yes\""] {
            let store = MemoryStore::new();
            store.write(PERMISSION_KEY, raw).unwrap();
            let (permission, replaced) = NetworkPermission::load(&store);
            assert!(!permission.enabled(), "raw: {raw}");
            assert!(replaced, "raw: {raw}");
        }
    }

    #[tokio::test]
    async fn watchers_observe_changes_and_share_state_between_clones() {
        let permission = NetworkPermission::new(true);
        let clone = permission.clone();
        let mut watch = permission.watch();
        assert!(watch.enabled());
        clone.set(false);
        assert!(!permission.enabled());
        assert!(!watch.enabled());
        assert!(!watch.changed().await);
        permission.set(true);
        assert!(watch.changed().await);
        let cloned = permission.clone();
        let mut orphan = cloned.watch();
        drop(cloned);
        drop(clone);
        drop(permission);
        assert!(!orphan.changed().await);
    }

    #[test]
    fn enabled_values_compare_by_their_flag() {
        assert_eq!(Enabled(true), Enabled(true));
        assert_ne!(Enabled(true), Enabled(false));
        assert_ne!(Enabled(false), Enabled(true));
        assert_eq!(Enabled(false), Enabled(false));
    }

    #[test]
    fn save_reports_store_errors() {
        struct ReadOnly;
        impl ChoiceStore for ReadOnly {
            fn read(&self, _key: &str) -> Option<String> {
                None
            }

            fn write(&self, _key: &str, _json: &str) -> Result<(), StoreError> {
                Err(StoreError::ReadOnly)
            }
        }
        assert!(matches!(
            NetworkPermission::default().save(&ReadOnly),
            Err(StoreError::ReadOnly)
        ));
    }
}
