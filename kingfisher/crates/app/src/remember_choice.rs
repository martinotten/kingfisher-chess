//! Shared rule for values remembered by flows under dotted keys.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// A failure while storing or encoding a remembered value.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The value fails the choice's validation or is not valid JSON.
    #[error("the value is not valid")]
    Invalid,
    /// The value could not be encoded as JSON.
    #[error("the value could not be encoded as JSON")]
    Encode(#[source] serde_json::Error),
    /// The store refuses writes because its backing file is read-only.
    #[error("the store is read-only")]
    ReadOnly,
    /// The backing storage could not be written.
    #[error("the store could not be written")]
    Unavailable(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// The key-value storage used by choices and by the flows that own them.
pub trait ChoiceStore: Send + Sync {
    /// Returns the stored JSON for `key`, or `None` when it is absent.
    fn read(&self, key: &str) -> Option<String>;

    /// Replaces the stored JSON for `key`.
    fn write(&self, key: &str, json: &str) -> Result<(), StoreError>;
}

/// A choice stored under one key, with its default and validation rule.
pub struct Choice<T> {
    key: String,
    validate: Box<dyn Fn(&T) -> bool + Send + Sync>,
}

impl<T> Choice<T> {
    /// Creates a choice stored under `key`, accepting only values that pass
    /// `validate`. Its default is [`Default::default`].
    pub fn new(key: &str, validate: impl Fn(&T) -> bool + Send + Sync + 'static) -> Self {
        Self {
            key: key.to_owned(),
            validate: Box::new(validate),
        }
    }
}

impl<T> Choice<T>
where
    T: Default + DeserializeOwned,
{
    /// Reads the stored value, replacing an unreadable or invalid one with the
    /// default. The flag is true when a stored value was replaced.
    pub fn read(&self, store: &dyn ChoiceStore) -> (T, bool) {
        let Some(json) = store.read(&self.key) else {
            return (T::default(), false);
        };
        match serde_json::from_str::<T>(&json) {
            Ok(value) if (self.validate)(&value) => (value, false),
            _ => (T::default(), true),
        }
    }
}

impl<T> Choice<T>
where
    T: Serialize + DeserializeOwned + PartialEq,
{
    /// Stores `value` unless it is already stored or fails validation.
    pub fn write(&self, store: &dyn ChoiceStore, value: &T) -> Result<(), StoreError> {
        if !(self.validate)(value) {
            return Err(StoreError::Invalid);
        }
        if let Some(existing) = store.read(&self.key)
            && serde_json::from_str::<T>(&existing).is_ok_and(|stored| &stored == value)
        {
            return Ok(());
        }
        let json = serde_json::to_string(value).map_err(StoreError::Encode)?;
        store.write(&self.key, &json)
    }
}

/// An in-memory choice store for tests and for a profile that cannot be read.
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: Mutex<BTreeMap<String, String>>,
}

impl MemoryStore {
    /// Creates an empty in-memory store.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, String>> {
        match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl ChoiceStore for MemoryStore {
    fn read(&self, key: &str) -> Option<String> {
        self.lock().get(key).cloned()
    }

    fn write(&self, key: &str, json: &str) -> Result<(), StoreError> {
        self.lock().insert(key.to_owned(), json.to_owned());
        Ok(())
    }
}

/// One value ready to be written by the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write<T> {
    value: T,
}

impl<T> Write<T> {
    /// Borrows the value to write.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// Takes the value to write.
    pub fn into_value(self) -> T {
        self.value
    }
}

/// What follows a finished write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next<T> {
    /// The newest waiting value must be written next.
    Write(Write<T>),
    /// Nothing is left to write.
    Done,
    /// The write failed; this newest value is kept for a later save or retry.
    Failed(T),
}

/// Serialises writes of one value so a slow older write cannot overtake a newer one.
pub struct SaveInOrder<T> {
    in_flight: Option<T>,
    waiting: Option<T>,
    failed: Option<T>,
    close_retried: bool,
}

impl<T: Clone> SaveInOrder<T> {
    /// Creates a settled state without a pending value.
    pub fn new() -> Self {
        Self {
            in_flight: None,
            waiting: None,
            failed: None,
            close_retried: false,
        }
    }

    /// Requests writing `value`.
    ///
    /// Returns the write to start now, or `None` when a write is in flight; the
    /// newest requested value waits in that case and replaces an older waiting one.
    pub fn save(&mut self, value: T) -> Option<Write<T>> {
        if self.in_flight.is_some() {
            self.waiting = Some(value);
            return None;
        }
        self.failed = None;
        self.close_retried = false;
        self.in_flight = Some(value.clone());
        Some(Write { value })
    }

    /// Starts writing the value kept after a failure, if no write is in flight.
    pub fn retry(&mut self) -> Option<Write<T>> {
        if self.in_flight.is_some() {
            return None;
        }
        let value = self.failed.take()?;
        self.in_flight = Some(value.clone());
        Some(Write { value })
    }

    /// Retries a failed value once while the window is closing.
    ///
    /// A later failure of this retry waits for a new save request instead of
    /// repeating the close attempt.
    pub fn retry_for_close(&mut self) -> Option<Write<T>> {
        if self.close_retried || self.failed.is_none() {
            return None;
        }
        let write = self.retry()?;
        self.close_retried = true;
        Some(write)
    }

    /// Ends the running write and selects what to do next.
    ///
    /// On success the newest waiting value is returned for writing, or [`Next::Done`].
    /// On failure a waiting newer value is returned for writing; only when nothing newer
    /// waits is the failed value kept and returned as [`Next::Failed`].
    pub fn finished(&mut self, succeeded: bool) -> Next<T> {
        let Some(active) = self.in_flight.take() else {
            return Next::Done;
        };
        if let Some(next) = self.waiting.take() {
            self.in_flight = Some(next.clone());
            self.failed = None;
            return Next::Write(Write { value: next });
        }
        if succeeded {
            return Next::Done;
        }
        self.failed = Some(active.clone());
        Next::Failed(active)
    }

    /// Whether no write is running and no newer value waits.
    pub fn is_settled(&self) -> bool {
        self.in_flight.is_none() && self.waiting.is_none()
    }
}

impl<T: Clone> Default for SaveInOrder<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde::{Deserialize, Serialize, Serializer};

    use super::*;

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Settings {
        depth: u8,
        auto_save: bool,
    }

    fn depth_choice() -> Choice<Settings> {
        Choice::new("analysis.settings", |value: &Settings| {
            depth_choice_valid(value)
        })
    }

    fn depth_choice_valid(value: &Settings) -> bool {
        (1..=10).contains(&value.depth)
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Failing;

    impl Serialize for Failing {
        fn serialize<S: Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("refused"))
        }
    }

    #[test]
    fn missing_key_yields_default_without_claiming_a_replacement() {
        let store = MemoryStore::new();
        let choice = depth_choice();
        let (value, replaced) = choice.read(&store);
        assert_eq!(value, Settings::default());
        assert!(!replaced);
    }

    #[test]
    fn valid_stored_json_is_returned_without_replacement() {
        let store = MemoryStore::new();
        store
            .write("analysis.settings", r#"{"depth":4,"auto_save":true}"#)
            .unwrap();
        let (value, replaced) = depth_choice().read(&store);
        assert_eq!(
            value,
            Settings {
                depth: 4,
                auto_save: true
            }
        );
        assert!(!replaced);
    }

    #[test]
    fn malformed_wrong_shape_and_invalid_values_become_default_and_are_flagged() {
        let store = MemoryStore::new();
        let choice = depth_choice();
        for raw in [
            "{",
            r#"{"depth":"deep"}"#,
            r#"{"depth":11,"auto_save":true}"#,
        ] {
            store.write("analysis.settings", raw).unwrap();
            let (value, replaced) = choice.read(&store);
            assert_eq!(value, Settings::default(), "raw: {raw}");
            assert!(replaced, "raw: {raw}");
        }
    }

    #[test]
    fn writing_stores_json_under_the_choice_key() {
        let store = MemoryStore::new();
        let choice = Choice::new("save_game.auto_save", |_: &bool| true);
        choice.write(&store, &true).unwrap();
        assert_eq!(store.read("save_game.auto_save").as_deref(), Some("true"));
        assert_eq!(choice.read(&store), (true, false));
        choice.write(&store, &false).unwrap();
        assert_eq!(store.read("save_game.auto_save").as_deref(), Some("false"));
        assert_eq!(choice.read(&store), (false, false));
    }

    #[test]
    fn writing_an_equal_value_does_not_call_the_store() {
        let store = CountingStore::new();
        store
            .inner
            .write(
                "analysis.settings",
                "{ \"depth\" : 4, \"auto_save\" : true }",
            )
            .unwrap();
        let value = Settings {
            depth: 4,
            auto_save: true,
        };
        depth_choice().write(&store, &value).unwrap();
        assert_eq!(store.writes.load(Ordering::SeqCst), 0);
        assert_eq!(
            store.inner.read("analysis.settings").as_deref(),
            Some("{ \"depth\" : 4, \"auto_save\" : true }")
        );
    }

    #[test]
    fn writing_a_different_or_missing_value_calls_the_store() {
        let store = CountingStore::new();
        let choice = Choice::new("save_game.auto_save", |_: &bool| true);
        choice.write(&store, &true).unwrap();
        choice.write(&store, &true).unwrap();
        choice.write(&store, &false).unwrap();
        assert_eq!(store.writes.load(Ordering::SeqCst), 2);
        assert_eq!(
            store.inner.read("save_game.auto_save").as_deref(),
            Some("false")
        );
    }

    #[test]
    fn writing_an_invalid_value_is_refused_without_writing() {
        let store = CountingStore::new();
        let choice = depth_choice();
        let invalid = Settings {
            depth: 99,
            auto_save: true,
        };
        assert!(matches!(
            choice.write(&store, &invalid),
            Err(StoreError::Invalid)
        ));
        assert_eq!(store.writes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn encoding_failure_is_reported_as_encode() {
        let store = MemoryStore::new();
        let choice = Choice::new("broken.value", |_: &Failing| true);
        assert!(matches!(
            choice.write(&store, &Failing),
            Err(StoreError::Encode(_))
        ));
    }

    #[test]
    fn memory_store_round_trips_overwrites_and_recovers_from_a_poisoned_lock() {
        let store = MemoryStore::default();
        assert_eq!(store.read("a.b"), None);
        store.write("a.b", "1").unwrap();
        store.write("c.d", "2").unwrap();
        store.write("a.b", "3").unwrap();
        assert_eq!(store.read("a.b").as_deref(), Some("3"));
        assert_eq!(store.read("c.d").as_deref(), Some("2"));
        let poison = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = store.entries.lock().unwrap();
            panic!("poison");
        }));
        assert!(poison.is_err());
        assert_eq!(store.read("a.b").as_deref(), Some("3"));
        store.write("e.f", "4").unwrap();
        assert_eq!(store.read("e.f").as_deref(), Some("4"));
    }

    struct CountingStore {
        inner: MemoryStore,
        writes: AtomicUsize,
    }

    impl CountingStore {
        fn new() -> Self {
            Self {
                inner: MemoryStore::new(),
                writes: AtomicUsize::new(0),
            }
        }
    }

    impl ChoiceStore for CountingStore {
        fn read(&self, key: &str) -> Option<String> {
            self.inner.read(key)
        }

        fn write(&self, key: &str, json: &str) -> Result<(), StoreError> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            self.inner.write(key, json)
        }
    }

    #[test]
    fn ordered_saves_write_a_then_the_newest_waiting_value() {
        let mut saves = SaveInOrder::default();
        assert!(saves.is_settled());
        let first = saves.save("A".to_owned()).expect("start A");
        assert_eq!(first.value(), "A");
        assert!(!saves.is_settled());
        assert!(saves.save("B".to_owned()).is_none());
        assert!(saves.save("C".to_owned()).is_none());
        assert_eq!(
            saves.finished(true),
            Next::Write(Write {
                value: "C".to_owned()
            })
        );
        assert!(!saves.is_settled());
        assert_eq!(saves.finished(true), Next::Done);
        assert!(saves.is_settled());
    }

    #[test]
    fn failed_write_keeps_the_newest_value_while_another_waits() {
        let mut saves = SaveInOrder::new();
        assert!(saves.save("A".to_owned()).is_some());
        assert!(saves.save("B".to_owned()).is_none());
        assert_eq!(
            saves.finished(false),
            Next::Write(Write {
                value: "B".to_owned()
            })
        );
        assert!(!saves.is_settled());
        assert_eq!(saves.finished(true), Next::Done);
        assert!(saves.is_settled());
        assert!(saves.retry().is_none());
    }

    #[test]
    fn close_retries_a_failed_value_only_once_until_a_new_save_arrives() {
        let mut saves = SaveInOrder::new();
        assert!(saves.save(1).is_some());
        assert_eq!(saves.finished(false), Next::Failed(1));
        let retried = saves.retry_for_close().expect("first close retry");
        assert_eq!(retried.value(), &1);
        assert_eq!(saves.finished(false), Next::Failed(1));
        assert!(saves.retry_for_close().is_none());
        assert!(saves.save(2).is_some());
        assert_eq!(saves.finished(false), Next::Failed(2));
        let retried = saves.retry_for_close().expect("new failure retries again");
        assert_eq!(retried.value(), &2);
    }

    #[test]
    fn failure_of_the_last_value_can_be_retried_or_replaced() {
        let mut saves = SaveInOrder::new();
        assert!(saves.save(1).is_some());
        assert_eq!(saves.finished(false), Next::Failed(1));
        assert_eq!(saves.finished(false), Next::Done);
        let retried = saves.retry().expect("retry last");
        assert_eq!(retried.value(), &1);
        assert_eq!(saves.finished(false), Next::Failed(1));
        assert_eq!(saves.save(2).map(Write::into_value), Some(2));
        assert!(saves.retry().is_none());
        assert_eq!(saves.finished(true), Next::Done);
        assert!(saves.is_settled());
    }
}
