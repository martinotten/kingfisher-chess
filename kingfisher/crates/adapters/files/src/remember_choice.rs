//! Stores remembered choices in one JSON file inside the profile folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use kingfisher_app::remember_choice::{ChoiceStore, StoreError};
use serde_json::{Map, Value};

use crate::write_atomically::{Expected, WriteError, write_atomically};

/// Name of the choice file inside the profile folder.
pub const FILE_NAME: &str = "choices.json";

const FORMAT: u64 = 1;
const FORMAT_FIELD: &str = "format";
const CHOICES_FIELD: &str = "choices";

/// Something the user should be told when a choice file was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreNotice {
    /// The file could not be read and was moved to this backup, never deleted.
    UnreadableFile {
        /// Path of the renamed backup file.
        backup: PathBuf,
    },
    /// The file was written by a newer version and stays untouched.
    NewerFormat {
        /// Format number found in the file.
        format: u64,
    },
}

/// A failure while opening the choice file.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The profile folder or choice file could not be inspected.
    #[error("the choice file could not be inspected")]
    Inspect(#[source] io::Error),
    /// An unreadable file could not be moved aside, so it stays in place.
    #[error("the unreadable choice file could not be moved aside")]
    Backup(#[source] io::Error),
}

/// A [`ChoiceStore`] backed by `<profile>/choices.json`.
pub struct FileChoiceStore {
    path: PathBuf,
    state: Mutex<State>,
}

/// Opens the choice file inside the profile folder.
///
/// An unreadable file is renamed to `choices.json.unreadable-<n>` and reported
/// through the notice. A file with a newer format number is reported and used
/// from memory only, so the newer file is never overwritten.
///
/// # Errors
///
/// Returns an [`OpenError`] when the profile location cannot be inspected or
/// an unreadable file cannot be moved aside.
pub fn open(profile_dir: &Path) -> Result<(FileChoiceStore, Option<StoreNotice>), OpenError> {
    let path = profile_dir.join(FILE_NAME);
    let (state, notice) = load(&path)?;
    let store = FileChoiceStore {
        path,
        state: Mutex::new(state),
    };
    Ok((store, notice))
}

impl FileChoiceStore {
    fn lock(&self) -> MutexGuard<'_, State> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// Returns the path of the backing choice file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ChoiceStore for FileChoiceStore {
    fn read(&self, key: &str) -> Option<String> {
        self.lock().read(key)
    }

    fn write(&self, key: &str, json: &str) -> Result<(), StoreError> {
        let value: Value = serde_json::from_str(json).map_err(|_| StoreError::Invalid)?;
        let mut state = self.lock();
        let mut next = state.clone();
        next.choices.insert(key.to_owned(), value);
        if next.mode == StoreMode::Writable {
            let bytes = next.encode().map_err(StoreError::Encode)?;
            write_atomically(&self.path, &bytes, Expected::Any).map_err(store_error)?;
        }
        *state = next;
        Ok(())
    }
}

#[derive(Clone)]
struct State {
    mode: StoreMode,
    choices: Map<String, Value>,
    extra: Map<String, Value>,
}

impl State {
    fn empty(mode: StoreMode) -> Self {
        Self {
            mode,
            choices: Map::new(),
            extra: Map::new(),
        }
    }

    fn read(&self, key: &str) -> Option<String> {
        self.choices
            .get(key)
            .and_then(|value| serde_json::to_string(value).ok())
    }

    fn encode(&self) -> Result<Vec<u8>, serde_json::Error> {
        let mut root = Map::new();
        root.insert(FORMAT_FIELD.to_owned(), Value::from(FORMAT));
        root.insert(
            CHOICES_FIELD.to_owned(),
            Value::Object(self.choices.clone()),
        );
        for (key, value) in &self.extra {
            root.insert(key.clone(), value.clone());
        }
        let mut bytes = serde_json::to_vec_pretty(&Value::Object(root))?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StoreMode {
    Writable,
    MemoryOnly,
}

fn load(path: &Path) -> Result<(State, Option<StoreNotice>), OpenError> {
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((State::empty(StoreMode::Writable), None));
        }
        Err(error) => return Err(OpenError::Inspect(error)),
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return quarantine(path),
    };
    match parse(&bytes) {
        Ok(opened) => Ok(opened),
        Err(()) => quarantine(path),
    }
}

fn parse(bytes: &[u8]) -> Result<(State, Option<StoreNotice>), ()> {
    let Ok(Value::Object(mut root)) = serde_json::from_slice::<Value>(bytes) else {
        return Err(());
    };
    let Some(format) = root.get(FORMAT_FIELD).and_then(Value::as_u64) else {
        return Err(());
    };
    if format > FORMAT {
        let choices = match root.get(CHOICES_FIELD) {
            Some(Value::Object(choices)) => choices.clone(),
            _ => Map::new(),
        };
        let state = State {
            mode: StoreMode::MemoryOnly,
            choices,
            extra: Map::new(),
        };
        return Ok((state, Some(StoreNotice::NewerFormat { format })));
    }
    if format != FORMAT {
        return Err(());
    }
    let choices = match root.remove(CHOICES_FIELD) {
        Some(Value::Object(choices)) => choices,
        Some(_) => return Err(()),
        None => Map::new(),
    };
    root.remove(FORMAT_FIELD);
    let state = State {
        mode: StoreMode::Writable,
        choices,
        extra: root,
    };
    Ok((state, None))
}

fn quarantine(path: &Path) -> Result<(State, Option<StoreNotice>), OpenError> {
    let backup = next_backup_path(path).map_err(OpenError::Backup)?;
    fs::rename(path, &backup).map_err(OpenError::Backup)?;
    let state = State::empty(StoreMode::Writable);
    Ok((state, Some(StoreNotice::UnreadableFile { backup })))
}

fn next_backup_path(path: &Path) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(FILE_NAME);
    let mut number = 1_u64;
    loop {
        let candidate = parent.join(format!("{name}.unreadable-{number}"));
        match fs::symlink_metadata(&candidate) {
            Ok(_) => number = number.wrapping_add(1),
            Err(_) => return Ok(candidate),
        }
    }
}

fn store_error(error: WriteError) -> StoreError {
    match error {
        WriteError::ReadOnly => StoreError::ReadOnly,
        other => StoreError::Unavailable(Box::new(other)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kingfisher_app::remember_choice::Choice;
    use tempfile::tempdir;

    use super::*;

    fn read_root(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    fn seed(dir: &Path, content: &str) -> PathBuf {
        let path = dir.join(FILE_NAME);
        fs::write(&path, content).unwrap();
        path
    }

    fn directory_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn missing_file_opens_empty_and_first_write_creates_format_one_json() {
        let dir = tempdir().unwrap();
        let (store, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, None);
        assert_eq!(store.path(), dir.path().join(FILE_NAME));
        assert_eq!(store.read("save_game.auto_save"), None);
        store.write("save_game.auto_save", "true").unwrap();
        let root = read_root(store.path());
        assert_eq!(root["format"], Value::from(1_u64));
        assert_eq!(root["choices"]["save_game.auto_save"], Value::Bool(true));
        assert_eq!(store.read("save_game.auto_save").as_deref(), Some("true"));
        assert_eq!(directory_names(dir.path()), vec![FILE_NAME]);
    }

    #[test]
    fn choice_reads_and_writes_through_the_file_store() {
        let dir = tempdir().unwrap();
        let (store, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, None);
        let choice = Choice::new("save_game.auto_save", |_: &bool| true);
        assert_eq!(choice.read(&store), (false, false));
        choice.write(&store, &true).unwrap();
        choice.write(&store, &true).unwrap();
        let (reopened, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, None);
        assert_eq!(choice.read(&reopened), (true, false));
    }

    #[test]
    fn unknown_choice_keys_and_top_level_fields_survive_writes() {
        let dir = tempdir().unwrap();
        let path = seed(
            dir.path(),
            r#"{
                "format": 1,
                "note": "keep me",
                "choices": {
                    "save_game.auto_save": true,
                    "future.flow.value": {"nested": [1, 2, 3]}
                }
            }"#,
        );
        let (store, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, None);
        store.write("analysis.depth", "4").unwrap();
        let root = read_root(&path);
        assert_eq!(root["note"], Value::from("keep me"));
        assert_eq!(root["choices"]["save_game.auto_save"], Value::Bool(true));
        assert_eq!(
            root["choices"]["future.flow.value"],
            serde_json::json!({"nested": [1, 2, 3]})
        );
        assert_eq!(root["choices"]["analysis.depth"], Value::from(4_u64));
        assert_eq!(store.read("save_game.auto_save").as_deref(), Some("true"));
        assert_eq!(
            serde_json::from_str::<Value>(&store.read("future.flow.value").unwrap()).unwrap(),
            serde_json::json!({"nested": [1, 2, 3]})
        );
    }

    #[test]
    fn unreadable_file_is_renamed_to_the_first_free_backup_and_reported() {
        let dir = tempdir().unwrap();
        let earlier = dir.path().join("choices.json.unreadable-1");
        fs::write(&earlier, "earlier backup").unwrap();
        let path = seed(dir.path(), "not json");
        let (store, notice) = open(dir.path()).unwrap();
        let backup = dir.path().join("choices.json.unreadable-2");
        assert_eq!(
            notice,
            Some(StoreNotice::UnreadableFile {
                backup: backup.clone()
            })
        );
        assert!(!path.exists());
        assert_eq!(fs::read_to_string(&earlier).unwrap(), "earlier backup");
        assert_eq!(fs::read_to_string(&backup).unwrap(), "not json");
        assert_eq!(store.read("anything"), None);
        store.write("save_game.auto_save", "true").unwrap();
        assert!(path.exists());
        assert_eq!(fs::read_to_string(&backup).unwrap(), "not json");
    }

    #[test]
    fn malformed_files_are_each_backed_up() {
        let cases = [
            "[]",
            "{}",
            r#"{"format":"one"}"#,
            r#"{"format":0}"#,
            r#"{"format":1,"choices":[]}"#,
        ];
        for content in cases {
            let dir = tempdir().unwrap();
            let path = seed(dir.path(), content);
            let (_, notice) = open(dir.path()).unwrap();
            let backup = dir.path().join("choices.json.unreadable-1");
            assert_eq!(
                notice,
                Some(StoreNotice::UnreadableFile {
                    backup: backup.clone()
                }),
                "{content}"
            );
            assert!(!path.exists());
            assert_eq!(fs::read_to_string(&backup).unwrap(), content);
        }
    }

    #[test]
    fn a_directory_at_the_choice_path_is_moved_to_a_backup() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        fs::create_dir(&path).unwrap();
        let (_, notice) = open(dir.path()).unwrap();
        let backup = dir.path().join("choices.json.unreadable-1");
        assert_eq!(
            notice,
            Some(StoreNotice::UnreadableFile {
                backup: backup.clone()
            })
        );
        assert!(backup.is_dir());
        assert!(!path.exists());
    }

    #[test]
    fn newer_format_is_reported_left_untouched_and_works_in_memory() {
        let dir = tempdir().unwrap();
        let original = r#"{
            "format": 2,
            "choices": {"future.key": {"value": 1}}
        }"#;
        let path = seed(dir.path(), original);
        let (store, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, Some(StoreNotice::NewerFormat { format: 2 }));
        assert_eq!(store.read("future.key").as_deref(), Some(r#"{"value":1}"#));
        store.write("future.key", "42").unwrap();
        store.write("save_game.auto_save", "true").unwrap();
        assert_eq!(store.read("future.key").as_deref(), Some("42"));
        assert_eq!(store.read("save_game.auto_save").as_deref(), Some("true"));
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(directory_names(dir.path()), vec![FILE_NAME]);
    }

    #[test]
    fn newer_format_without_choices_starts_empty_in_memory() {
        let dir = tempdir().unwrap();
        let path = seed(dir.path(), r#"{"format":9}"#);
        let (store, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, Some(StoreNotice::NewerFormat { format: 9 }));
        assert_eq!(store.read("any.key"), None);
        store.write("any.key", "true").unwrap();
        assert_eq!(store.read("any.key").as_deref(), Some("true"));
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"format":9}"#);
    }

    #[test]
    fn several_writes_in_a_row_leave_a_valid_file_with_every_value() {
        let dir = tempdir().unwrap();
        let (store, _) = open(dir.path()).unwrap();
        for value in 0..40_u32 {
            store.write("counter.value", &value.to_string()).unwrap();
            store.write(&format!("other.key_{value}"), "true").unwrap();
        }
        assert_eq!(store.read("counter.value").as_deref(), Some("39"));
        let (reopened, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, None);
        assert_eq!(reopened.read("counter.value").as_deref(), Some("39"));
        for value in 0..40_u32 {
            assert_eq!(
                reopened.read(&format!("other.key_{value}")).as_deref(),
                Some("true")
            );
        }
        assert_eq!(directory_names(dir.path()), vec![FILE_NAME]);
    }

    fn write_worker(store: &FileChoiceStore, worker: u32) {
        for item in 0..20_u32 {
            let key = format!("worker.{worker}.item.{item}");
            store.write(&key, "true").unwrap();
        }
    }

    #[test]
    fn concurrent_writes_through_one_store_keep_every_key() {
        let dir = tempdir().unwrap();
        let (store, _) = open(dir.path()).unwrap();
        let store = Arc::new(store);
        std::thread::scope(|scope| {
            for worker in 0..4_u32 {
                let store = Arc::clone(&store);
                scope.spawn(move || write_worker(&store, worker));
            }
        });
        let (reopened, notice) = open(dir.path()).unwrap();
        assert_eq!(notice, None);
        for worker in 0..4_u32 {
            for item in 0..20_u32 {
                let key = format!("worker.{worker}.item.{item}");
                assert_eq!(reopened.read(&key).as_deref(), Some("true"), "{key}");
            }
        }
        assert_eq!(directory_names(dir.path()), vec![FILE_NAME]);
    }

    #[test]
    fn invalid_json_is_refused_without_creating_a_file() {
        let dir = tempdir().unwrap();
        let (store, _) = open(dir.path()).unwrap();
        assert!(matches!(
            store.write("key", "not json"),
            Err(StoreError::Invalid)
        ));
        assert_eq!(store.read("key"), None);
        assert!(!store.path().exists());
    }

    #[test]
    fn read_only_file_is_refused_without_changing_memory_or_disk() {
        let dir = tempdir().unwrap();
        let (store, _) = open(dir.path()).unwrap();
        store.write("first", "1").unwrap();
        let before = fs::read(store.path()).unwrap();
        let original = fs::metadata(store.path()).unwrap().permissions();
        let mut read_only = original.clone();
        read_only.set_readonly(true);
        fs::set_permissions(store.path(), read_only).unwrap();
        assert!(matches!(
            store.write("second", "2"),
            Err(StoreError::ReadOnly)
        ));
        assert_eq!(store.read("second"), None);
        assert_eq!(fs::read(store.path()).unwrap(), before);
        fs::set_permissions(store.path(), original).unwrap();
    }

    #[test]
    fn blocked_target_is_reported_as_unavailable_without_changing_state() {
        let dir = tempdir().unwrap();
        let (store, _) = open(dir.path()).unwrap();
        fs::create_dir(store.path()).unwrap();
        let result = store.write("third", "3");
        assert!(matches!(result, Err(StoreError::Unavailable(_))));
        assert_eq!(store.read("third"), None);
        assert_eq!(directory_names(dir.path()), vec![FILE_NAME]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_backup_name_that_cannot_be_created_reports_a_backup_error() {
        let dir = tempdir().unwrap();
        let mut profile = dir.path().to_path_buf();
        while profile.as_os_str().len() < 4075 {
            let remaining = 4075 - profile.as_os_str().len() - 1;
            let length = remaining.clamp(1, 200);
            profile.push("a".repeat(length));
            fs::create_dir(&profile).unwrap();
        }
        let path = profile.join(FILE_NAME);
        fs::write(&path, "unreadable").unwrap();
        let result = open(&profile);
        assert!(matches!(result, Err(OpenError::Backup(_))));
        assert_eq!(fs::read_to_string(&path).unwrap(), "unreadable");
    }

    #[test]
    fn a_backup_name_for_a_bare_file_uses_the_current_directory() {
        let backup = next_backup_path(Path::new("missing-choice-file.json")).unwrap();
        assert_eq!(backup.parent(), Some(Path::new(".")));
        assert_eq!(
            backup.file_name().unwrap(),
            "missing-choice-file.json.unreadable-1"
        );
    }

    #[test]
    fn inspecting_an_impossible_profile_location_reports_an_error() {
        let dir = tempdir().unwrap();
        let blocker = dir.path().join("profile");
        fs::write(&blocker, "not a folder").unwrap();
        let result = open(&blocker);
        assert!(matches!(result, Err(OpenError::Inspect(_))));
    }
}
