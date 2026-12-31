//! The user's list of installed UCI engines and how they are identified.

mod apply_options;

use serde::{Deserialize, Serialize};

use super::parse_catalog::EngineEntry;
use crate::remember_choice::{Choice, ChoiceStore, StoreError};
use crate::run_engine::{
    EngineBinary, EngineDescription, EngineError, EngineId, EngineLauncher, EngineOption,
    OptionValue,
};
use crate::run_jobs::Cancel;
use std::path::Path;

/// Key of the stored list of installed engines.
pub const INSTALLED_ENGINES_KEY: &str = "install_engine.engines";

/// Why an engine could not be added to the installed list.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InstalledEngineError {
    /// The binary path is empty.
    #[error("the engine path is empty")]
    EmptyPath,
    /// The engine did not report a name in its UCI handshake.
    #[error("the program is not a UCI chess engine")]
    MissingName,
    /// An engine with this path is already installed.
    #[error("the engine is already installed")]
    DuplicatePath,
    /// The engine id is not in the installed list.
    #[error("the engine is not installed")]
    UnknownEngine,
    /// The UCI option name is not offered by this engine.
    #[error("the engine does not offer the option {name}")]
    UnknownOption {
        /// Option name that was not offered.
        name: String,
    },
    /// The value is not valid for the UCI option.
    #[error("the value for {name} was rejected: {reason}")]
    InvalidOptionValue {
        /// Option name that received the invalid value.
        name: String,
        /// Why the value was refused.
        reason: crate::run_engine::OptionRejection,
    },
}

/// One engine the user installed, with its stable id and UCI name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledEngine {
    id: EngineId,
    name: String,
    binary: EngineBinary,
    #[serde(default)]
    options: Vec<EngineOption>,
    #[serde(default)]
    values: Vec<OptionValue>,
    #[serde(default)]
    managed_folder: Option<std::path::PathBuf>,
}

impl InstalledEngine {
    /// Stable identifier derived from the binary path.
    pub fn id(&self) -> &EngineId {
        &self.id
    }

    /// Display name reported by the engine's `id name`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Binary and arguments started for this engine.
    pub fn binary(&self) -> &EngineBinary {
        &self.binary
    }

    /// Folder Kingfisher installed for this engine, moved to the trash on removal.
    ///
    /// Engines chosen from a file have no managed folder and only leave the list.
    pub fn managed_folder(&self) -> Option<&Path> {
        self.managed_folder.as_deref()
    }

    /// Whether the binary path is missing according to `is_file`.
    pub fn path_missing(&self, is_file: &dyn Fn(&Path) -> bool) -> bool {
        !is_file(&self.binary.path)
    }
}

/// All installed engines in display order, persisted through the choice store.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstalledEngines {
    entries: Vec<InstalledEngine>,
}

impl InstalledEngines {
    /// Reads the list from `store`. The flag is true when an unreadable or
    /// invalid stored value was replaced by the default.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        choice().read(store)
    }

    /// Stores the list.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        choice().write(store, self)
    }

    /// Installed engines in display order.
    pub fn entries(&self) -> &[InstalledEngine] {
        &self.entries
    }

    /// Whether no engine is installed.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether an engine binary with this path is already installed.
    pub fn contains_path(&self, binary: &EngineBinary) -> bool {
        self.entries
            .iter()
            .any(|engine| engine.binary.path == binary.path)
    }

    /// Adds an engine whose UCI handshake reported `name`.
    ///
    /// # Errors
    ///
    /// Returns an error for an empty path, an empty name, or a duplicate path.
    pub fn add(
        &mut self,
        binary: EngineBinary,
        name: &str,
    ) -> Result<InstalledEngine, InstalledEngineError> {
        self.add_described(
            binary,
            &EngineDescription {
                name: name.to_owned(),
                ..EngineDescription::default()
            },
        )
    }

    /// Adds an engine with the options reported by its UCI handshake.
    ///
    /// # Errors
    ///
    /// Returns an error for an empty path, an empty name, or a duplicate path.
    pub fn add_described(
        &mut self,
        binary: EngineBinary,
        description: &EngineDescription,
    ) -> Result<InstalledEngine, InstalledEngineError> {
        self.add_with_folder(binary, description, None)
    }

    /// Adds an engine unpacked into a Kingfisher-managed install folder.
    pub(crate) fn add_managed(
        &mut self,
        binary: EngineBinary,
        description: &EngineDescription,
        folder: std::path::PathBuf,
    ) -> Result<InstalledEngine, InstalledEngineError> {
        self.add_with_folder(binary, description, Some(folder))
    }

    fn add_with_folder(
        &mut self,
        binary: EngineBinary,
        description: &EngineDescription,
        managed_folder: Option<std::path::PathBuf>,
    ) -> Result<InstalledEngine, InstalledEngineError> {
        if binary.path.as_os_str().is_empty() {
            return Err(InstalledEngineError::EmptyPath);
        }
        let name = description.name.trim();
        if name.is_empty() {
            return Err(InstalledEngineError::MissingName);
        }
        if self.contains_path(&binary) {
            return Err(InstalledEngineError::DuplicatePath);
        }
        let entry = InstalledEngine {
            id: stable_engine_id(&binary.path),
            name: name.to_owned(),
            binary,
            options: description.options.clone(),
            values: Vec::new(),
            managed_folder,
        };
        self.entries.push(entry.clone());
        Ok(entry)
    }

    /// Removes the engine with `id`, returning whether it was installed.
    pub fn remove(&mut self, id: &EngineId) -> bool {
        let before = self.entries.len();
        self.entries.retain(|engine| engine.id != *id);
        self.entries.len() != before
    }

    /// Whether `entry` is already installed by display name or managed folder.
    pub fn is_installed(&self, entry: &EngineEntry) -> bool {
        let title = if entry.version.is_empty() {
            entry.name.trim().to_owned()
        } else {
            format!("{} {}", entry.name.trim(), entry.version.trim())
        };
        let base = entry.install_folder_name();
        self.entries.iter().any(|engine| {
            if engine.name.trim().eq_ignore_ascii_case(&title) {
                return true;
            }
            engine
                .managed_folder()
                .and_then(|folder| folder.file_name())
                .and_then(|name| name.to_str())
                .is_some_and(|folder| folder_matches_entry(folder, &base))
        })
    }

    /// Installed engines whose binary paths are missing according to `is_file`.
    pub fn missing<'a>(
        &'a self,
        is_file: &'a dyn Fn(&Path) -> bool,
    ) -> impl Iterator<Item = &'a InstalledEngine> {
        self.entries
            .iter()
            .filter(move |engine| engine.path_missing(is_file))
    }
}

fn folder_matches_entry(folder: &str, base: &str) -> bool {
    folder == base
        || folder
            .strip_prefix(base)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|suffix| {
                !suffix.is_empty() && suffix.chars().all(|character| character.is_ascii_digit())
            })
}

/// Stable identifier for an engine binary path.
pub fn stable_engine_id(path: &std::path::Path) -> EngineId {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    EngineId::new(format!("engine-{hash:016x}"))
}

/// Performs a UCI handshake and returns the engine's `id name`.
///
/// # Errors
///
/// Returns the launcher failure, or [`EngineError::NotAnEngine`] when the
/// engine did not report a name.
pub async fn identify_engine(
    launcher: &dyn EngineLauncher,
    binary: &EngineBinary,
    cancel: &Cancel,
) -> Result<String, EngineError> {
    Ok(describe_engine(launcher, binary, cancel).await?.name)
}

/// Performs a UCI handshake and returns the full engine description.
///
/// # Errors
///
/// Returns the launcher failure, or [`EngineError::NotAnEngine`] when the
/// engine did not report a name.
pub async fn describe_engine(
    launcher: &dyn EngineLauncher,
    binary: &EngineBinary,
    cancel: &Cancel,
) -> Result<EngineDescription, EngineError> {
    let session = launcher.launch(binary.clone(), cancel.clone()).await?;
    let mut description = session.description().clone();
    session.close().await;
    description.name = description.name.trim().to_owned();
    if description.name.is_empty() {
        return Err(EngineError::NotAnEngine);
    }
    Ok(description)
}

/// Starts an engine briefly and presses one of its UCI button options.
///
/// # Errors
///
/// Returns the launcher, option or close failure.
pub async fn press_option(
    launcher: &dyn EngineLauncher,
    binary: &EngineBinary,
    option: &str,
    cancel: &Cancel,
) -> Result<(), EngineError> {
    let mut session = launcher.launch(binary.clone(), cancel.clone()).await?;
    let result = session
        .configure(&[OptionValue::Button {
            name: option.to_owned(),
        }])
        .await;
    session.close().await;
    result
}

fn engine_is_valid(engine: &InstalledEngine) -> bool {
    if engine
        .managed_folder
        .as_ref()
        .is_some_and(|folder| folder.as_os_str().is_empty())
    {
        return false;
    }
    let option_names: Vec<&str> = engine.options.iter().map(EngineOption::name).collect();
    let unique_options = option_names.iter().enumerate().all(|(index, name)| {
        !name.is_empty()
            && option_names
                .iter()
                .skip(index + 1)
                .all(|other| other != name)
    });
    let values_valid = engine.values.iter().all(|value| {
        engine
            .options
            .iter()
            .find(|option| option.name().eq_ignore_ascii_case(value.name()))
            .is_some_and(|option| option.check(value).is_ok())
    });
    !engine.id.as_str().is_empty()
        && !engine.name.is_empty()
        && !engine.binary.path.as_os_str().is_empty()
        && unique_options
        && values_valid
}

fn choice() -> Choice<InstalledEngines> {
    Choice::new(INSTALLED_ENGINES_KEY, |installed: &InstalledEngines| {
        installed.entries.iter().enumerate().all(|(index, engine)| {
            engine_is_valid(engine)
                && installed
                    .entries
                    .iter()
                    .skip(index + 1)
                    .all(|other| other.id != engine.id && other.binary.path != engine.binary.path)
        })
    })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::cognitive_complexity,
        clippy::disallowed_methods,
        clippy::disallowed_types,
        reason = "tests exercise the async engine probe and the whole installed list"
    )]

    use std::path::PathBuf;
    use std::sync::Arc;

    use futures_util::future::BoxFuture;

    use super::*;
    use crate::remember_choice::MemoryStore;
    use crate::run_engine::{EngineDescription, EngineSession, LineSink, SearchEnd, SearchRequest};

    struct FakeLauncher {
        name: String,
        closed: Arc<std::sync::atomic::AtomicUsize>,
    }

    struct FakeSession {
        description: EngineDescription,
        closed: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl EngineLauncher for FakeLauncher {
        fn launch(
            &self,
            _engine: EngineBinary,
            _cancel: Cancel,
        ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
            let name = self.name.clone();
            let closed = Arc::clone(&self.closed);
            Box::pin(async move {
                Ok(Box::new(FakeSession {
                    description: EngineDescription {
                        name,
                        ..EngineDescription::default()
                    },
                    closed,
                }) as Box<dyn EngineSession>)
            })
        }
    }

    impl EngineSession for FakeSession {
        fn description(&self) -> &EngineDescription {
            &self.description
        }

        fn configure<'a>(
            &'a mut self,
            _options: &'a [crate::run_engine::OptionValue],
        ) -> BoxFuture<'a, Result<(), EngineError>> {
            Box::pin(async { Ok(()) })
        }

        fn search<'a>(
            &'a mut self,
            _request: SearchRequest,
            _cancel: Cancel,
            _on_line: LineSink,
        ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
            Box::pin(async { Err(EngineError::NotAnEngine) })
        }

        fn log(&self) -> crate::run_engine::EngineLog {
            crate::run_engine::EngineLog::new(1)
        }

        fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
            self.closed
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async {})
        }
    }

    #[test]
    fn installed_engines_add_with_stable_ids_names_and_remove() {
        let store = MemoryStore::new();
        let mut installed = InstalledEngines::default();
        let first = installed
            .add(EngineBinary::new("/a/stockfish"), "Stockfish 17")
            .unwrap();
        let second = installed
            .add(EngineBinary::new("/b/stockfish"), "Stockfish 17")
            .unwrap();
        assert_ne!(first.id(), second.id());
        assert_eq!(
            first.id(),
            &stable_engine_id(&PathBuf::from("/a/stockfish"))
        );
        assert_eq!(first.name(), "Stockfish 17");
        assert_eq!(
            installed
                .add(EngineBinary::new("/a/stockfish"), "Duplicate")
                .unwrap_err()
                .to_string(),
            "the engine is already installed"
        );
        assert_eq!(
            installed
                .add(EngineBinary::new(""), "Empty")
                .unwrap_err()
                .to_string(),
            "the engine path is empty"
        );
        assert_eq!(
            installed
                .add(EngineBinary::new("/c/x"), " ")
                .unwrap_err()
                .to_string(),
            "the program is not a UCI chess engine"
        );
        installed.save(&store).unwrap();
        let (loaded, replaced) = InstalledEngines::load(&store);
        assert!(!replaced);
        assert_eq!(loaded, installed);
        assert!(installed.remove(first.id()));
        assert!(!installed.remove(first.id()));
    }

    #[test]
    fn stored_invalid_engine_lists_reset_with_a_flag() {
        let store = MemoryStore::new();
        store
            .write(
                INSTALLED_ENGINES_KEY,
                r#"[{"id":"","name":"x","binary":{"path":"/x","arguments":[]}}]"#,
            )
            .unwrap();
        assert!(InstalledEngines::load(&store).1);
        store.write(INSTALLED_ENGINES_KEY, "not json").unwrap();
        assert!(InstalledEngines::load(&store).1);
        store
            .write(
                INSTALLED_ENGINES_KEY,
                r#"[{"id":"a","name":"A","binary":{"path":"","arguments":[]}}]"#,
            )
            .unwrap();
        assert!(InstalledEngines::load(&store).1);
    }

    #[test]
    fn installed_engine_key_names_the_install_engine_store() {
        assert_eq!(INSTALLED_ENGINES_KEY, "install_engine.engines");
    }

    #[test]
    fn missing_paths_are_checked_through_the_file_port() {
        let mut installed = InstalledEngines::default();
        let entry = installed
            .add(EngineBinary::new("/missing/engine"), "E")
            .unwrap();
        let files = |path: &Path| path == Path::new("/present/engine");
        assert_eq!(installed.missing(&files).count(), 1);
        let mut installed = InstalledEngines::default();
        installed
            .add(EngineBinary::new("/present/engine"), "E")
            .unwrap();
        assert_eq!(installed.missing(&files).count(), 0);
        assert_eq!(entry.name(), "E");
    }

    #[tokio::test]
    async fn identify_engine_returns_the_uci_name_and_rejects_unnamed_programs() {
        let closed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let launcher = FakeLauncher {
            name: "Stockfish 17.1".to_owned(),
            closed: Arc::clone(&closed),
        };
        let binary = EngineBinary::new("/engine");
        let mut session = FakeSession {
            description: EngineDescription {
                name: "Fake".to_owned(),
                ..EngineDescription::default()
            },
            closed: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        };
        assert_eq!(session.description().name, "Fake");
        assert!(session.configure(&[]).await.is_ok());
        let request = SearchRequest {
            searchmoves: Vec::new(),
            position: shakmaty::Chess::new(),
            moves: Vec::new(),
            multipv: crate::run_engine::MultiPv::default(),
            limit: crate::run_engine::SearchLimit::Infinite,
        };
        assert_eq!(
            session
                .search(request, Cancel::new(), LineSink::new(|_| {}))
                .await
                .unwrap_err(),
            EngineError::NotAnEngine
        );
        assert!(session.log().entries().is_empty());
        let name = identify_engine(&launcher, &binary, &Cancel::new())
            .await
            .unwrap();
        assert_eq!(name, "Stockfish 17.1");
        assert_eq!(closed.load(std::sync::atomic::Ordering::SeqCst), 1);
        let unnamed = FakeLauncher {
            name: "  ".to_owned(),
            closed,
        };
        let error = identify_engine(&unnamed, &binary, &Cancel::new())
            .await
            .unwrap_err();
        assert_eq!(error, EngineError::NotAnEngine);
    }
}
