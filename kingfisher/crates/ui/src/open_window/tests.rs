#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "workspace routes exercise several focus contexts in one window"
)]

mod arrange_questions;
mod change_keys;
mod change_settings;
mod close_activities;
mod connect_account;
mod count_entries;
mod find_help;
mod insert_game;
mod move_focus;
mod name_tabs;
mod open_launch;
mod open_neighbour;
mod paste_game;
mod play_games;
mod practice_openings;
mod review_games;
mod save_image;
mod set_up_position;
mod show_databases;
mod show_explorer;
mod show_sections;
mod solve_puzzles;
mod start_restoring;
mod store_accounts;
mod store_databases;
mod store_online;
mod summarize_player;

use play_games::FakePlay;
use practice_openings::FakePractice;
use solve_puzzles::FakePuzzles;

use kingfisher_app::run_engine::EngineId;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_channel::mpsc::UnboundedSender;
use futures_util::future::BoxFuture;
use gpui::{
    App, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, WindowHandle,
};
use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::analyse_position::{
    AnalyseError, AnalysisSnapshot, EngineAnalysis, EngineConfig, EngineStatus, PositionPath,
    ShownLines,
};
use kingfisher_app::browse_files::{
    BrowseError, EntryPath, EntryStatus, FileEntry, FileKind, FileShelf, GameCounter, MoveEntry,
    NewFile, NewFolder, RenameEntry,
};
use kingfisher_app::install_engine::{
    DownloadedEngine, EngineEntry, EngineError as CatalogueError, EngineTarget,
    INSTALLED_ENGINES_KEY, InstalledEngines, stable_engine_id,
};
use kingfisher_app::locate_game::FileStamp;
use kingfisher_app::open_game::{FileBytes, GameFileReader, Launch, OpenGameError};
use kingfisher_app::play_sound::port::{PlayRequest, SoundPlayer};
use kingfisher_app::practice_openings::PracticeStore;
use kingfisher_app::remember_choice::{ChoiceStore, MemoryStore, StoreError};
use kingfisher_app::restore_session::{
    FileMeta, QuarantineReason, RestoreSessionError, SessionFilePort,
};
use kingfisher_app::run_engine::{
    EngineBinary, EngineDescription, EngineError, EngineLogDirection, EngineLogEntry, EngineOption,
    MultiPv, OptionValue, ScoreBound, SearchLine,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::save_game::{
    PlanExpectation, ReadFile, SaveFilePort, SaveGameError, SavePlan, WrittenFile,
};
use kingfisher_app::save_image::{ImageKind, SaveImageError, SaveImagePort};
use kingfisher_domain::position_score::Score;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Position};

use super::start_environment::{
    AnalysisPorts, DatabasePorts, DownloadEngines, EnginePorts, FilePorts, GamePorts,
    NewPathPrompt, OpenFileShelf, PlayPorts, PlayRuntime, PracticePorts, ProbeEngine, PromptError,
    PromptPaths, PuzzlePorts, ReviewPorts, Services, SpawnJobs, StartAnalysis, WorkspacePorts,
};
use super::{AnalysisControl, Workspace, open_window};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

const PGN_ONE: &str = "[Event \"One\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";
const PGN_TWO: &str =
    "[Event \"Two\"]\n[White \"Carol\"]\n[Black \"Dave\"]\n[Result \"0-1\"]\n\n1. d4 d5 1... 0-1\n";
const PGN_GAME: &str = "[Event \"Test\"]\n[White \"Garry\"]\n[Black \"Veselin\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[derive(Clone)]
struct Stored {
    bytes: Vec<u8>,
    stamp: FileStamp,
}

fn stamp_for(bytes: &[u8], nanos: Option<u64>) -> FileStamp {
    let mut sha = [0u8; 32];
    for (index, byte) in bytes.iter().enumerate() {
        let slot = index % 32;
        sha[slot] = sha[slot].wrapping_mul(31).wrapping_add(*byte);
    }
    sha[31] = sha[31].wrapping_add(bytes.len() as u8);
    FileStamp::new(bytes.len() as u64, nanos, sha)
}

struct MemState {
    files: BTreeMap<PathBuf, Stored>,
    dirs: HashSet<PathBuf>,
    read_only: HashSet<PathBuf>,
    session: Option<Vec<u8>>,
    backups: Vec<(PathBuf, Vec<u8>)>,
    clock: u64,
    fail_session_read: bool,
    fail_session_write: bool,
    fail_backup: bool,
    fail_meta: bool,
    fail_save_write: bool,
}

struct MemoryFs {
    state: Mutex<MemState>,
}

impl Default for MemoryFs {
    fn default() -> Self {
        Self {
            state: Mutex::new(MemState {
                files: BTreeMap::new(),
                dirs: HashSet::new(),
                read_only: HashSet::new(),
                session: None,
                backups: Vec::new(),
                clock: 1,
                fail_session_read: false,
                fail_session_write: false,
                fail_backup: false,
                fail_meta: false,
                fail_save_write: false,
            }),
        }
    }
}

impl MemoryFs {
    fn put(&self, path: &Path, text: &str) -> FileStamp {
        self.put_bytes(path, text.as_bytes())
    }

    fn put_bytes(&self, path: &Path, bytes: &[u8]) -> FileStamp {
        let mut state = lock(&self.state);
        state.clock += 1;
        let stamp = stamp_for(bytes, Some(state.clock));
        state.files.insert(
            path.to_path_buf(),
            Stored {
                bytes: bytes.to_vec(),
                stamp,
            },
        );
        stamp
    }

    fn bytes(&self, path: &Path) -> Option<Vec<u8>> {
        lock(&self.state)
            .files
            .get(path)
            .map(|file| file.bytes.clone())
    }

    fn text(&self, path: &Path) -> Option<String> {
        self.bytes(path)
            .and_then(|bytes| String::from_utf8(bytes).ok())
    }

    fn remove(&self, path: &Path) {
        lock(&self.state).files.remove(path);
    }

    fn add_dir(&self, path: &Path) {
        lock(&self.state).dirs.insert(path.to_path_buf());
    }

    fn set_read_only(&self, path: &Path) {
        lock(&self.state).read_only.insert(path.to_path_buf());
    }

    fn set_session(&self, bytes: &[u8]) {
        lock(&self.state).session = Some(bytes.to_vec());
    }

    fn session(&self) -> Option<Vec<u8>> {
        lock(&self.state).session.clone()
    }

    fn backups(&self) -> Vec<(PathBuf, Vec<u8>)> {
        lock(&self.state).backups.clone()
    }

    fn fail_session_read(&self, value: bool) {
        lock(&self.state).fail_session_read = value;
    }

    fn fail_session_write(&self, value: bool) {
        lock(&self.state).fail_session_write = value;
    }

    fn fail_backup(&self, value: bool) {
        lock(&self.state).fail_backup = value;
    }

    fn fail_meta(&self, value: bool) {
        lock(&self.state).fail_meta = value;
    }

    fn fail_save_write(&self, value: bool) {
        lock(&self.state).fail_save_write = value;
    }
}

impl GameFileReader for MemoryFs {
    fn read_file(&self, path: &Path) -> Result<FileBytes, OpenGameError> {
        let state = lock(&self.state);
        if state.dirs.contains(path) {
            return Err(OpenGameError::IsDirectory(path.to_path_buf()));
        }
        let Some(file) = state.files.get(path) else {
            return Err(OpenGameError::NotFound(path.to_path_buf()));
        };
        Ok(FileBytes {
            path: path.to_path_buf(),
            bytes: file.bytes.clone(),
            stamp: file.stamp,
        })
    }

    fn is_file(&self, path: &Path) -> bool {
        lock(&self.state).files.contains_key(path)
    }
}

impl SaveImagePort for MemoryFs {
    fn write_image(&self, path: &Path, svg: &str, kind: ImageKind) -> Result<(), SaveImageError> {
        if path.starts_with("/full") {
            return Err(SaveImageError::DiskFull(path.to_path_buf()));
        }
        self.put(path, &format!("{kind:?} {svg}"));
        Ok(())
    }
}

impl SaveFilePort for MemoryFs {
    fn read_file(&self, path: &Path) -> Result<Option<ReadFile>, SaveGameError> {
        let state = lock(&self.state);
        if state.dirs.contains(path) {
            return Err(SaveGameError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::other("directory"),
            });
        }
        Ok(state.files.get(path).map(|file| ReadFile {
            bytes: file.bytes.clone(),
            stamp: file.stamp,
        }))
    }

    fn write_file(&self, plan: &SavePlan) -> Result<WrittenFile, SaveGameError> {
        let mut state = lock(&self.state);
        if state.fail_save_write {
            return Err(SaveGameError::Io {
                path: plan.path.clone(),
                source: std::io::Error::other("disk full"),
            });
        }
        if state.read_only.contains(&plan.path) {
            return Err(SaveGameError::ReadOnly(plan.path.clone()));
        }
        let existing = state.files.get(&plan.path);
        match &plan.expectation {
            PlanExpectation::CreateNew => {
                if existing.is_some() {
                    return Err(SaveGameError::AlreadyExists(plan.path.clone()));
                }
            }
            PlanExpectation::Replace { expected } => match existing {
                Some(file) if file.stamp.has_same_content(expected) => {}
                _ => return Err(SaveGameError::ChangedElsewhere(plan.path.clone())),
            },
        }
        state.clock += 1;
        let stamp = stamp_for(&plan.bytes, Some(state.clock));
        state.files.insert(
            plan.path.clone(),
            Stored {
                bytes: plan.bytes.clone(),
                stamp,
            },
        );
        Ok(WrittenFile {
            path: plan.path.clone(),
            stamp,
        })
    }
}

fn session_io(path: &Path, message: &str) -> RestoreSessionError {
    RestoreSessionError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::other(message),
    }
}

impl SessionFilePort for MemoryFs {
    fn read_session(&self) -> Result<Option<Vec<u8>>, RestoreSessionError> {
        let state = lock(&self.state);
        if state.fail_session_read {
            return Err(session_io(Path::new("tabs.json"), "read failed"));
        }
        Ok(state.session.clone())
    }

    fn quarantine_session(&self, reason: QuarantineReason) -> Result<PathBuf, RestoreSessionError> {
        let mut state = lock(&self.state);
        if state.fail_backup {
            return Err(RestoreSessionError::Backup {
                path: PathBuf::from("tabs.json"),
                source: std::io::Error::other("backup failed"),
            });
        }
        let suffix = match reason {
            QuarantineReason::Unreadable => "unreadable",
            QuarantineReason::NewerVersion { version } => {
                return Ok(backup_name(&mut state, &format!("newer-v{version}")));
            }
        };
        Ok(backup_name(&mut state, suffix))
    }

    fn write_session(&self, bytes: &[u8]) -> Result<(), RestoreSessionError> {
        let mut state = lock(&self.state);
        if state.fail_session_write {
            return Err(session_io(Path::new("tabs.json"), "write failed"));
        }
        state.session = Some(bytes.to_vec());
        Ok(())
    }

    fn file_meta(&self, path: &Path) -> Result<Option<FileMeta>, RestoreSessionError> {
        let state = lock(&self.state);
        if state.fail_meta || state.dirs.contains(path) {
            return Err(session_io(path, "meta failed"));
        }
        Ok(state.files.get(path).map(|file| FileMeta {
            len: file.stamp.len(),
            modified_nanos: file.stamp.modified_nanos(),
        }))
    }

    fn file_stamp(&self, path: &Path) -> Result<Option<FileStamp>, RestoreSessionError> {
        let state = lock(&self.state);
        if state.fail_meta || state.dirs.contains(path) {
            return Err(session_io(path, "stamp failed"));
        }
        Ok(state.files.get(path).map(|file| file.stamp))
    }
}

fn backup_name(state: &mut MemState, suffix: &str) -> PathBuf {
    let bytes = state.session.take().unwrap_or_default();
    let path = PathBuf::from(format!("tabs.json.{suffix}"));
    state.backups.push((path.clone(), bytes));
    path
}

#[derive(Default)]
struct QueueJobs {
    queue: Mutex<VecDeque<Box<dyn FnOnce() + Send>>>,
    drop_next: AtomicBool,
}

impl QueueJobs {
    fn pending(&self) -> usize {
        lock(&self.queue).len()
    }

    fn run_next(&self) -> bool {
        let work = lock(&self.queue).pop_front();
        if let Some(work) = work {
            work();
            true
        } else {
            false
        }
    }

    fn run_one(&self) {
        assert!(self.run_next(), "expected a queued job");
    }

    fn drop_next_job(&self) {
        self.drop_next.store(true, Ordering::SeqCst);
    }
}

impl SpawnJobs for QueueJobs {
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        if self.drop_next.swap(false, Ordering::SeqCst) {
            drop(work);
            return;
        }
        lock(&self.queue).push_back(work);
    }
}

#[derive(Default)]
struct FakeProbe {
    results: Mutex<HashMap<PathBuf, Result<String, EngineError>>>,
    descriptions: Mutex<HashMap<PathBuf, EngineDescription>>,
    calls: Mutex<Vec<PathBuf>>,
    buttons: Mutex<Vec<(PathBuf, String)>>,
    button_error: Mutex<Option<EngineError>>,
    panic_describe: AtomicBool,
}

impl FakeProbe {
    fn set(&self, path: &Path, result: Result<&str, EngineError>) {
        lock(&self.results).insert(path.to_path_buf(), result.map(str::to_owned));
    }

    fn set_description(&self, path: &Path, description: EngineDescription) {
        lock(&self.descriptions).insert(path.to_path_buf(), description);
    }

    fn button_calls(&self) -> Vec<(PathBuf, String)> {
        lock(&self.buttons).clone()
    }

    fn set_button_error(&self, error: Option<EngineError>) {
        *lock(&self.button_error) = error;
    }

    fn panic_next_describe(&self) {
        self.panic_describe.store(true, Ordering::SeqCst);
    }
}

impl ProbeEngine for FakeProbe {
    fn probe(&self, binary: &EngineBinary, _cancel: Cancel) -> Result<String, EngineError> {
        lock(&self.calls).push(binary.path.clone());
        if let Some(result) = lock(&self.results).get(&binary.path) {
            return result.clone();
        }
        if let Some(description) = lock(&self.descriptions).get(&binary.path) {
            return Ok(description.name.clone());
        }
        let name = binary
            .path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Engine");
        Ok(name.to_owned())
    }

    fn describe(
        &self,
        binary: &EngineBinary,
        cancel: Cancel,
    ) -> Result<EngineDescription, EngineError> {
        if self.panic_describe.swap(false, Ordering::SeqCst) {
            panic!("probe job failed");
        }
        lock(&self.calls).push(binary.path.clone());
        if let Some(description) = lock(&self.descriptions).get(&binary.path) {
            return Ok(description.clone());
        }
        self.probe(binary, cancel).map(|name| EngineDescription {
            name,
            ..EngineDescription::default()
        })
    }

    fn press_option(
        &self,
        binary: &EngineBinary,
        option: &str,
        _cancel: Cancel,
    ) -> Result<(), EngineError> {
        if let Some(error) = lock(&self.button_error).clone() {
            return Err(error);
        }
        lock(&self.buttons).push((binary.path.clone(), option.to_owned()));
        Ok(())
    }
}

#[derive(Default)]
struct FakeShelf {
    entries: Mutex<Vec<FileEntry>>,
    list_error: Mutex<Option<BrowseError>>,
}

impl FakeShelf {
    fn set_entries(&self, entries: Vec<FileEntry>) {
        *lock(&self.entries) = entries;
    }

    fn set_list_error(&self, error: Option<BrowseError>) {
        *lock(&self.list_error) = error;
    }
}

fn find_entry_mut<'a>(entries: &'a mut [FileEntry], path: &EntryPath) -> Option<&'a mut FileEntry> {
    for entry in entries {
        if &entry.path == path {
            return Some(entry);
        }
        if let Some(found) = find_entry_mut(&mut entry.children, path) {
            return Some(found);
        }
    }
    None
}

fn remove_entry_at(entries: &mut Vec<FileEntry>, path: &EntryPath) -> bool {
    if let Some(index) = entries.iter().position(|entry| &entry.path == path) {
        entries.remove(index);
        return true;
    }
    entries
        .iter_mut()
        .any(|entry| remove_entry_at(&mut entry.children, path))
}

fn test_entry(path: &str, name: &str, kind: FileKind, children: Vec<FileEntry>) -> FileEntry {
    FileEntry {
        path: EntryPath::from_path(PathBuf::from(path)).expect("path"),
        name: name.to_owned(),
        kind,
        tags: Vec::new(),
        game_count: None,
        status: EntryStatus::Readable,
        modified: None,
        children,
    }
}

impl FileShelf for FakeShelf {
    fn list(&self) -> Result<Vec<FileEntry>, BrowseError> {
        if let Some(error) = lock(&self.list_error).clone() {
            return Err(error);
        }
        Ok(lock(&self.entries).clone())
    }

    fn count_games(&self, path: &EntryPath, _count: GameCounter<'_>) -> Result<u64, BrowseError> {
        let mut entries = lock(&self.entries);
        let entry = find_entry_mut(&mut entries, path).ok_or(BrowseError::NotFound)?;
        if entry.name == "locked" {
            return Err(BrowseError::PermissionDenied);
        }
        Ok(entry.name.len() as u64)
    }

    fn create_file(&self, request: &NewFile) -> Result<EntryPath, BrowseError> {
        let name = format!("{}.pgn", request.name().as_str());
        let path = EntryPath::from_path(request.parent().as_path().join(&name))?;
        let mut entries = lock(&self.entries);
        if find_entry_mut(&mut entries, &path).is_some() {
            return Err(BrowseError::AlreadyExists);
        }
        let entry = test_entry(
            path.as_path().to_string_lossy().as_ref(),
            request.name().as_str(),
            request.kind(),
            Vec::new(),
        );
        if request.parent().is_root() {
            entries.push(entry);
        } else {
            let parent =
                find_entry_mut(&mut entries, request.parent()).ok_or(BrowseError::NotFound)?;
            parent.children.push(entry);
        }
        Ok(path)
    }

    fn create_folder(&self, request: &NewFolder) -> Result<EntryPath, BrowseError> {
        let path = EntryPath::from_path(request.parent().as_path().join(request.name().as_str()))?;
        let mut entries = lock(&self.entries);
        if find_entry_mut(&mut entries, &path).is_some() {
            return Err(BrowseError::AlreadyExists);
        }
        let entry = test_entry(
            path.as_path().to_string_lossy().as_ref(),
            request.name().as_str(),
            FileKind::Folder,
            Vec::new(),
        );
        if request.parent().is_root() {
            entries.push(entry);
        } else {
            let parent =
                find_entry_mut(&mut entries, request.parent()).ok_or(BrowseError::NotFound)?;
            parent.children.push(entry);
        }
        Ok(path)
    }

    fn rename(&self, request: &RenameEntry) -> Result<EntryPath, BrowseError> {
        let mut entries = lock(&self.entries);
        let Some(entry) = find_entry_mut(&mut entries, request.path()).cloned() else {
            return Err(BrowseError::NotFound);
        };
        remove_entry_at(&mut entries, request.path());
        let new_name = if entry.kind == FileKind::Folder {
            request.new_name().as_str().to_owned()
        } else {
            format!("{}.pgn", request.new_name().as_str())
        };
        let parent = request.path().as_path().parent().unwrap_or(Path::new(""));
        let path = EntryPath::from_path(parent.join(&new_name))?;
        let mut moved = entry;
        moved.path = path.clone();
        moved.name = request.new_name().as_str().to_owned();
        entries.push(moved);
        Ok(path)
    }

    fn move_entry(&self, request: &MoveEntry) -> Result<EntryPath, BrowseError> {
        Ok(request.path().clone())
    }

    fn duplicate(&self, path: &EntryPath) -> Result<EntryPath, BrowseError> {
        Ok(path.clone())
    }

    fn delete(&self, path: &EntryPath) -> Result<(), BrowseError> {
        if remove_entry_at(&mut lock(&self.entries), path) {
            Ok(())
        } else {
            Err(BrowseError::NotFound)
        }
    }

    fn set_kind(&self, _path: &EntryPath, _kind: FileKind) -> Result<(), BrowseError> {
        Ok(())
    }
}

struct FakeOpener {
    shelf: Arc<FakeShelf>,
    roots: Mutex<Vec<PathBuf>>,
    error: Mutex<Option<BrowseError>>,
}

impl FakeOpener {
    fn set_error(&self, error: Option<BrowseError>) {
        *lock(&self.error) = error;
    }
}

impl OpenFileShelf for FakeOpener {
    fn open(&self, root: &Path) -> Result<Arc<dyn FileShelf>, BrowseError> {
        if let Some(error) = lock(&self.error).clone() {
            return Err(error);
        }
        lock(&self.roots).push(root.to_path_buf());
        Ok(Arc::clone(&self.shelf) as Arc<dyn FileShelf>)
    }
}

struct FakeDownloads {
    catalogues: Mutex<VecDeque<Result<Vec<EngineEntry>, CatalogueError>>>,
    downloads: Mutex<VecDeque<Result<DownloadedEngine, CatalogueError>>>,
    catalogue_calls: Mutex<usize>,
    download_calls: Mutex<usize>,
    discard_calls: Mutex<usize>,
    discard_error: Mutex<Option<CatalogueError>>,
    trash_calls: Mutex<Vec<PathBuf>>,
    trash_error: Mutex<Option<CatalogueError>>,
    ignore_cancel: AtomicBool,
    last_cancel: Mutex<Option<Cancel>>,
}

impl FakeDownloads {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            catalogues: Mutex::new(VecDeque::new()),
            downloads: Mutex::new(VecDeque::new()),
            catalogue_calls: Mutex::new(0),
            download_calls: Mutex::new(0),
            discard_calls: Mutex::new(0),
            discard_error: Mutex::new(None),
            trash_calls: Mutex::new(Vec::new()),
            trash_error: Mutex::new(None),
            ignore_cancel: AtomicBool::new(false),
            last_cancel: Mutex::new(None),
        })
    }

    fn push_catalogue(&self, result: Result<Vec<EngineEntry>, CatalogueError>) {
        lock(&self.catalogues).push_back(result);
    }

    fn push_download(&self, result: Result<DownloadedEngine, CatalogueError>) {
        lock(&self.downloads).push_back(result);
    }

    fn catalogue_calls(&self) -> usize {
        *lock(&self.catalogue_calls)
    }

    fn download_calls(&self) -> usize {
        *lock(&self.download_calls)
    }

    fn discard_calls(&self) -> usize {
        *lock(&self.discard_calls)
    }

    fn fail_discard(&self, error: CatalogueError) {
        *lock(&self.discard_error) = Some(error);
    }

    fn ignore_cancel(&self) {
        self.ignore_cancel.store(true, Ordering::SeqCst);
    }

    fn allow_discard(&self) {
        *lock(&self.discard_error) = None;
    }

    fn last_cancel_cancelled(&self) -> bool {
        lock(&self.last_cancel)
            .as_ref()
            .is_some_and(|cancel| cancel.is_cancelled())
    }

    fn trash_calls(&self) -> Vec<PathBuf> {
        lock(&self.trash_calls).clone()
    }

    fn fail_trash(&self, error: CatalogueError) {
        *lock(&self.trash_error) = Some(error);
    }
}

impl DownloadEngines for FakeDownloads {
    fn list_catalogue(
        &self,
        _target: &EngineTarget,
        _cancel: Cancel,
    ) -> Result<Vec<EngineEntry>, CatalogueError> {
        *lock(&self.catalogue_calls) += 1;
        lock(&self.catalogues)
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()))
    }

    fn download_engine(
        &self,
        _entry: &EngineEntry,
        progress: Arc<dyn Fn(u64) + Send + Sync>,
        cancel: Cancel,
    ) -> Result<DownloadedEngine, CatalogueError> {
        *lock(&self.download_calls) += 1;
        *lock(&self.last_cancel) = Some(cancel.clone());
        if cancel.is_cancelled() && !self.ignore_cancel.load(Ordering::SeqCst) {
            return Err(CatalogueError::Request(RequestError::Cancelled));
        }
        progress(2);
        progress(5);
        lock(&self.downloads)
            .pop_front()
            .unwrap_or(Ok(DownloadedEngine::new(
                PathBuf::from("/downloaded/engine"),
                5,
            )))
    }

    fn discard_download(&self, _download: &DownloadedEngine) -> Result<(), CatalogueError> {
        *lock(&self.discard_calls) += 1;
        lock(&self.discard_error).clone().map_or(Ok(()), Err)
    }

    fn trash_engine_folder(&self, folder: &Path) -> Result<(), CatalogueError> {
        lock(&self.trash_calls).push(folder.to_path_buf());
        lock(&self.trash_error).clone().map_or(Ok(()), Err)
    }
}

struct FakePrompts {
    paths: Mutex<VecDeque<Result<Option<Vec<PathBuf>>, String>>>,
    new_paths: Mutex<VecDeque<Result<Option<PathBuf>, String>>>,
    folders: Mutex<VecDeque<Result<Option<PathBuf>, String>>>,
    path_calls: Mutex<Vec<String>>,
    new_calls: Mutex<Vec<(String, Option<String>)>>,
    folder_calls: Mutex<Vec<String>>,
}

impl FakePrompts {
    fn new() -> Self {
        Self {
            paths: Mutex::new(VecDeque::new()),
            new_paths: Mutex::new(VecDeque::new()),
            folders: Mutex::new(VecDeque::new()),
            path_calls: Mutex::new(Vec::new()),
            new_calls: Mutex::new(Vec::new()),
            folder_calls: Mutex::new(Vec::new()),
        }
    }

    fn push_paths(&self, result: Result<Option<Vec<PathBuf>>, String>) {
        lock(&self.paths).push_back(result);
    }

    fn push_new_path(&self, result: Result<Option<PathBuf>, String>) {
        lock(&self.new_paths).push_back(result);
    }

    fn push_folder(&self, result: Result<Option<PathBuf>, String>) {
        lock(&self.folders).push_back(result);
    }

    fn path_call_count(&self) -> usize {
        lock(&self.path_calls).len()
    }

    fn new_path_calls(&self) -> Vec<(String, Option<String>)> {
        lock(&self.new_calls).clone()
    }
}

impl PromptPaths for FakePrompts {
    fn prompt_for_paths(
        &self,
        _cx: &App,
        title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<Vec<PathBuf>>, PromptError>> {
        lock(&self.path_calls).push(title.to_owned());
        let result = lock(&self.paths)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }

    fn prompt_for_new_path(
        &self,
        _cx: &App,
        prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        lock(&self.new_calls).push((
            prompt.title.to_owned(),
            prompt.suggested_name.map(str::to_owned),
        ));
        let result = lock(&self.new_paths)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }

    fn prompt_for_folder(
        &self,
        _cx: &App,
        title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        lock(&self.folder_calls).push(title.to_owned());
        let result = lock(&self.folders)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }
}

struct FakeControl {
    snapshot: Arc<Mutex<AnalysisSnapshot>>,
    configs: Vec<EngineConfig>,
    drops: Arc<std::sync::atomic::AtomicUsize>,
    shutdown: Mutex<Option<futures_channel::oneshot::Receiver<()>>>,
}

impl Drop for FakeControl {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

impl AnalysisControl for FakeControl {
    fn snapshot(&self) -> AnalysisSnapshot {
        lock(&self.snapshot).clone()
    }

    fn configurations(&self) -> Vec<EngineConfig> {
        self.configs.clone()
    }

    fn navigate(&self, position: PositionPath) {
        let mut state = lock(&self.snapshot);
        let shown = position.position().clone();
        state.position = shown.clone();
        for engine in &mut state.engines {
            engine.lines = ShownLines::Empty {
                position: shown.clone(),
            };
        }
    }

    fn set_engine_enabled(&self, engine: &EngineId, enabled: bool) -> Result<(), AnalyseError> {
        let mut state = lock(&self.snapshot);
        if let Some(item) = state.engines.iter_mut().find(|item| &item.id == engine) {
            item.enabled = enabled;
            item.status = if enabled {
                EngineStatus::Finished
            } else {
                EngineStatus::Off
            };
            return Ok(());
        }
        Err(AnalyseError::UnknownEngine(engine.clone()))
    }

    fn engine_log(&self, engine: &EngineId) -> Vec<EngineLogEntry> {
        let snapshot = self.snapshot();
        if !snapshot.engine(engine).is_some_and(|state| state.enabled) {
            return Vec::new();
        }
        let text = format!("info string {}", engine.as_str());
        let direction = EngineLogDirection::Received;
        vec![EngineLogEntry { direction, text }]
    }

    fn changed(&self) -> BoxFuture<'_, ()> {
        Box::pin(async { std::future::pending::<()>().await })
    }

    fn shutdown(&self) -> BoxFuture<'static, ()> {
        let receiver = lock(&self.shutdown).take();
        Box::pin(async move {
            if let Some(receiver) = receiver {
                receiver.await.unwrap_or(());
            }
        })
    }
}

struct FakeAnalysis {
    starts: Mutex<Vec<(PositionPath, Vec<EngineConfig>)>>,
    snapshots: Mutex<Vec<Arc<Mutex<AnalysisSnapshot>>>>,
    drops: Arc<std::sync::atomic::AtomicUsize>,
    fail: AtomicBool,
    shutdown_senders: Mutex<Vec<futures_channel::oneshot::Sender<()>>>,
    hold_shutdown: AtomicBool,
}

impl Default for FakeAnalysis {
    fn default() -> Self {
        Self {
            starts: Mutex::new(Vec::new()),
            snapshots: Mutex::new(Vec::new()),
            drops: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            fail: AtomicBool::new(false),
            shutdown_senders: Mutex::new(Vec::new()),
            hold_shutdown: AtomicBool::new(false),
        }
    }
}

impl FakeAnalysis {
    fn starts(&self) -> usize {
        lock(&self.starts).len()
    }

    fn last_snapshot(&self) -> Option<Arc<Mutex<AnalysisSnapshot>>> {
        lock(&self.snapshots).last().cloned()
    }

    fn last_engine_ids(&self) -> Vec<EngineId> {
        lock(&self.starts)
            .last()
            .map(|(_, configs)| configs.iter().map(|config| config.id.clone()).collect())
            .unwrap_or_default()
    }

    fn drop_count(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }

    fn set_fail(&self, value: bool) {
        self.fail.store(value, Ordering::SeqCst);
    }

    fn hold_shutdown(&self) {
        self.hold_shutdown.store(true, Ordering::SeqCst);
    }

    fn release_shutdowns(&self) {
        for sender in lock(&self.shutdown_senders).drain(..) {
            sender.send(()).unwrap_or(());
        }
    }
}

impl StartAnalysis for FakeAnalysis {
    fn start(
        &self,
        position: PositionPath,
        engines: Vec<EngineConfig>,
    ) -> Result<Box<dyn AnalysisControl>, AnalyseError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(AnalyseError::DuplicateEngine(EngineId::new("broken")));
        }
        let shown = position.position().clone();
        let analyses: Vec<EngineAnalysis> = engines
            .iter()
            .map(|config| EngineAnalysis {
                id: config.id.clone(),
                name: config.name.clone(),
                settings: config.settings.clone(),
                enabled: false,
                status: EngineStatus::Off,
                lines: ShownLines::Empty {
                    position: shown.clone(),
                },
            })
            .collect();
        let snapshot = Arc::new(Mutex::new(AnalysisSnapshot {
            position: position.position().clone(),
            allowed: true,
            engines: analyses,
        }));
        lock(&self.starts).push((position, engines.clone()));
        lock(&self.snapshots).push(Arc::clone(&snapshot));
        let (sender, receiver) = futures_channel::oneshot::channel();
        if self.hold_shutdown.load(Ordering::SeqCst) {
            lock(&self.shutdown_senders).push(sender);
        } else {
            sender.send(()).unwrap_or(());
        }
        Ok(Box::new(FakeControl {
            snapshot,
            configs: engines,
            drops: Arc::clone(&self.drops),
            shutdown: Mutex::new(Some(receiver)),
        }))
    }
}

struct Clock {
    elapsed: Arc<Mutex<Duration>>,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

impl Clock {
    fn new() -> Self {
        Self {
            elapsed: Arc::new(Mutex::new(Duration::ZERO)),
            calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    fn advance(&self, amount: Duration) {
        *lock(&self.elapsed) += amount;
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn closure(&self) -> Arc<dyn Fn() -> Duration + Send + Sync> {
        let elapsed = Arc::clone(&self.elapsed);
        let calls = Arc::clone(&self.calls);
        Arc::new(move || {
            calls.fetch_add(1, Ordering::SeqCst);
            *lock(&elapsed)
        })
    }
}

#[derive(Default)]
struct RecordingSound {
    requests: Mutex<Vec<PlayRequest>>,
}

impl SoundPlayer for RecordingSound {
    fn play(&self, request: PlayRequest) {
        lock(&self.requests).push(request);
    }
}

struct Harness {
    fs: Arc<MemoryFs>,
    jobs: Arc<QueueJobs>,
    prompts: Arc<FakePrompts>,
    analysis: Arc<FakeAnalysis>,
    probe: Arc<FakeProbe>,
    shelf: Arc<FakeShelf>,
    opener: Arc<FakeOpener>,
    downloads: Arc<FakeDownloads>,
    play: Arc<FakePlay>,
    puzzles: Arc<FakePuzzles>,
    practice: Arc<FakePractice>,
    permission: Arc<NetworkPermission>,
    accounts: Arc<store_accounts::FakeAccounts>,
    online: Arc<store_online::FakeOnline>,
    sound: Arc<RecordingSound>,
    choices: Arc<MemoryStore>,
    databases: Arc<store_databases::FakeDatabases>,
    clock: Clock,
    dir: PathBuf,
    /// Later starts of the program hand over through this.
    starts: Mutex<Option<UnboundedSender<Launch>>>,
}

impl Harness {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "kf-ui-test-{}-{}",
            std::process::id(),
            unique_number()
        ));
        let shelf = Arc::new(FakeShelf::default());
        let fs = Arc::new(MemoryFs::default());
        Self {
            practice: Arc::new(FakePractice::new(Arc::clone(&fs))),
            fs,
            jobs: Arc::new(QueueJobs::default()),
            prompts: Arc::new(FakePrompts::new()),
            analysis: Arc::new(FakeAnalysis::default()),
            probe: Arc::new(FakeProbe::default()),
            shelf: Arc::clone(&shelf),
            opener: Arc::new(FakeOpener {
                shelf,
                roots: Mutex::new(Vec::new()),
                error: Mutex::new(None),
            }),
            downloads: FakeDownloads::new(),
            play: FakePlay::new(),
            puzzles: Arc::new(FakePuzzles::default()),
            permission: Arc::new(NetworkPermission::new(true)),
            accounts: Arc::default(),
            online: Arc::default(),
            sound: Arc::new(RecordingSound::default()),
            choices: Arc::new(MemoryStore::new()),
            databases: Arc::new(store_databases::FakeDatabases::default()),
            clock: Clock::new(),
            dir,
            starts: Mutex::default(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn restarted(&self) -> Self {
        let shelf = Arc::new(FakeShelf::default());
        Self {
            fs: Arc::clone(&self.fs),
            jobs: Arc::new(QueueJobs::default()),
            prompts: Arc::new(FakePrompts::new()),
            analysis: Arc::new(FakeAnalysis::default()),
            probe: Arc::new(FakeProbe::default()),
            shelf: Arc::clone(&shelf),
            opener: Arc::new(FakeOpener {
                shelf,
                roots: Mutex::new(Vec::new()),
                error: Mutex::new(None),
            }),
            downloads: FakeDownloads::new(),
            play: FakePlay::new(),
            puzzles: Arc::clone(&self.puzzles),
            practice: Arc::clone(&self.practice),
            permission: Arc::new(NetworkPermission::new(true)),
            accounts: Arc::clone(&self.accounts),
            online: Arc::default(),
            sound: Arc::new(RecordingSound::default()),
            choices: Arc::clone(&self.choices),
            databases: Arc::clone(&self.databases),
            clock: Clock::new(),
            dir: self.dir.clone(),
            starts: Mutex::default(),
        }
    }

    fn services(&self) -> Services {
        self.services_with(
            Arc::clone(&self.choices) as Arc<dyn ChoiceStore>,
            Launch::default(),
        )
    }

    fn services_with(&self, choices: Arc<dyn ChoiceStore>, launch: Launch) -> Services {
        let (starts, launches) = futures_channel::mpsc::unbounded();
        starts.unbounded_send(launch).expect("the first start");
        *lock(&self.starts) = Some(starts);
        Services {
            game: GamePorts {
                reader: Arc::clone(&self.fs) as Arc<dyn GameFileReader>,
                save_port: Arc::clone(&self.fs) as Arc<dyn SaveFilePort>,
                session_port: Arc::clone(&self.fs) as Arc<dyn SessionFilePort>,
                save_service: Arc::new(kingfisher_app::save_game::SaveService::new()),
                images: Arc::clone(&self.fs) as Arc<dyn SaveImagePort>,
                prompts: Arc::clone(&self.prompts) as Arc<dyn PromptPaths>,
                data_dir: self.dir.clone(),
            },
            analysis: AnalysisPorts {
                start: Arc::clone(&self.analysis) as Arc<dyn StartAnalysis>,
            },
            engines: EnginePorts {
                probe: Arc::clone(&self.probe) as Arc<dyn ProbeEngine>,
                downloads: Arc::clone(&self.downloads) as Arc<dyn DownloadEngines>,
                permission: Arc::clone(&self.permission),
                target: EngineTarget::new("linux", false).expect("target"),
            },
            reviews: ReviewPorts {
                create: Arc::new(|| panic!("window tests have no runtime for reviews")),
            },
            play: PlayPorts {
                runtime: Arc::clone(&self.play) as Arc<dyn PlayRuntime>,
                today: Arc::new(|| "2026.12.30".to_owned()),
            },
            puzzles: PuzzlePorts {
                databases: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::solve_puzzles::PuzzleDatabasePort>,
                sessions: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::solve_puzzles::PuzzleSessionPort>,
                importer: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::import_puzzles::ImportPuzzlesPort>,
                lists: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::import_puzzles::PuzzleListPort>,
                runtime: Arc::clone(&self.puzzles)
                    as Arc<dyn super::start_environment::PuzzleRuntime>,
            },
            practice: PracticePorts {
                store: Arc::clone(&self.practice) as Arc<dyn PracticeStore>,
                now: self.practice.time(),
            },
            files: FilePorts {
                shelf: Arc::clone(&self.shelf) as Arc<dyn FileShelf>,
                opener: Arc::clone(&self.opener) as Arc<dyn OpenFileShelf>,
                root: self.dir.join("games"),
            },
            databases: DatabasePorts {
                catalog: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::browse_databases::DatabaseCatalogPort>,
                create: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::create_database::CreateDatabasePort>,
                import: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::import_games::ImportGamesPort>,
                export: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::export_games::ExportGamesPort>,
                insert: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::insert_game::InsertGamePort>,
                clean: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::clean_database::CleanDatabasePort>,
                export_target: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::export_games::ExportTargetPort>,
                find: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::find_games::FindGamesPort>,
                players: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::summarize_player::SummarizePlayerPort>,
                explore: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::explore_position::ExplorePositionPort>,
                folder: self.dir.join("databases"),
            },
            accounts: self.accounts.ports(),
            online: self.online.ports(),
            updates: self.online.releases(),
            workspace: WorkspacePorts {
                choices,
                jobs: Arc::clone(&self.jobs) as Arc<dyn SpawnJobs>,
                clock: self.clock.closure(),
                launches,
                startup_problems: Vec::new(),
            },
            sound: Arc::clone(&self.sound) as Arc<dyn SoundPlayer>,
        }
    }
}

fn unique_number() -> u64 {
    static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NUMBER.fetch_add(1, Ordering::SeqCst)
}

fn settle(visual: &mut VisualTestContext, harness: &Harness) {
    loop {
        let mut ran = false;
        while harness.jobs.run_next() {
            ran = true;
            visual.run_until_parked();
        }
        visual.run_until_parked();
        if !ran && harness.jobs.pending() == 0 {
            break;
        }
    }
}

async fn open_workspace(
    cx: &mut TestAppContext,
    services: Services,
) -> (WindowHandle<Workspace>, VisualTestContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    cx.update(|cx| {
        Language::English.apply(cx);
    });
    let async_app = cx.to_async();
    let window = open_window(&async_app, services)
        .await
        .expect("the window opens");
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.activate_window();
        window.refresh();
    });
    visual.run_until_parked();
    (window, visual)
}

fn advance_ui(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

fn pump_ui(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn click_debug(visual: &mut VisualTestContext, id: &str) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    let id: &'static str = Box::leak(id.to_owned().into_boxed_str());
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing bounds {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .unwrap_or_default()
}

fn workspace_click<T>(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    f: impl FnOnce(&mut Workspace, &mut gpui::Context<Workspace>) -> T,
) -> T {
    handle
        .update(visual, |ws, _window, cx| f(ws, cx))
        .expect("workspace open")
}

#[gpui::test]
async fn opens_window_with_start_tab_and_toolbar(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace").is_some());
    assert!(visual.debug_bounds("tab-bar").is_some());
    assert!(visual.debug_bounds("start-page").is_some());
    assert!(visual.debug_bounds("workspace-toolbar").is_some());
    assert!(visual.debug_bounds("start-new-game").is_some());
    assert!(visual.debug_bounds("start-open-file").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Kingfisher"));
    let parsed: serde_json::Value = serde_json::from_str(&tree).expect("tree json");
    assert_eq!(
        parsed
            .get("frame")
            .and_then(|frame| frame.get("window_title"))
            .and_then(serde_json::Value::as_str),
        Some("Kingfisher")
    );
    let window_label = parsed
        .get("nodes")
        .and_then(serde_json::Value::as_object)
        .and_then(|nodes| {
            nodes.values().find_map(|node| {
                let aria = node.get("aria")?;
                (aria.get("role").and_then(serde_json::Value::as_str) == Some("Window"))
                    .then(|| aria.get("label").and_then(serde_json::Value::as_str))
                    .flatten()
            })
        });
    assert_eq!(window_label, Some("Kingfisher"));
    let root = handle.root(cx).expect("root handle");
    let tab_count = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(tab_count, 1);
}

#[gpui::test]
async fn new_game_opens_a_game_tab_with_editable_board(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("analysis-view").is_some());
    let root = handle.root(cx).expect("root");
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(len, 2);
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::NewGame)
    ));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(len, 3);
}

#[gpui::test]
async fn opening_one_game_path_opens_it_and_tracks_recent(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    let tabs = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(tabs.len() >= 2);
    assert!(
        tabs.iter()
            .any(|title| matches!(title, kingfisher_app::arrange_tabs::TabTitle::File { .. }))
    );
    let recent = root.read_with(cx, |ws, _| ws.recent.entries.clone());
    assert_eq!(
        recent.first().map(|entry| entry.path.clone()),
        Some(path.clone())
    );
    let stored = harness.choices.read(kingfisher_app::open_game::RECENT_KEY);
    assert!(stored.is_some());
}

#[gpui::test]
async fn many_game_file_shows_a_virtualised_chooser_and_escape_cancels(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("many.pgn");
    let mut content = String::new();
    for index in 0..1000 {
        content.push_str(&format!(
            "[Event \"Game {index}\"]\n[White \"W{index}\"]\n[Black \"B{index}\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n"
        ));
    }
    harness.fs.put(&path, &content);
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    assert!(visual.debug_bounds("chooser-row-0").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Choose a game"));
    assert!(tree.contains("W0") && tree.contains("B0"));
    assert!(!tree.contains("W999"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_none());
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        1
    );
}

#[gpui::test]
async fn chooser_keyboard_opens_a_game_and_ctrl_o_asks_again(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("three.pgn");
    let content = format!("{PGN_ONE}\n{PGN_TWO}\n{PGN_ONE}");
    harness.fs.put(&path, &content);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("down enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    let index = root.read_with(cx, |ws, _| {
        match ws.tabs.active_tab().map(|tab| tab.title()) {
            Some(kingfisher_app::arrange_tabs::TabTitle::File { index, .. }) => index,
            _ => 99,
        }
    });
    assert_eq!(index, 1);
    visual.simulate_keystrokes("ctrl-o");
    settle(&mut visual, &harness);
    assert_eq!(harness.prompts.path_call_count(), 2);
}

#[gpui::test]
async fn opening_an_already_open_file_activates_the_existing_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let first_len = root.read_with(cx, |ws, _| ws.tabs.len());
    let first_active = root.read_with(cx, |ws, _| ws.tabs.active().map(|id| id.get()));
    click_debug(&mut visual, "tab-new");
    settle(&mut visual, &harness);
    let second_len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(second_len, first_len + 1);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    click_debug(&mut visual, "toolbar-open");
    settle(&mut visual, &harness);
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    let active = root.read_with(cx, |ws, _| ws.tabs.active().map(|id| id.get()));
    assert_eq!(len, second_len);
    assert_eq!(active, first_active);
}

#[gpui::test]
async fn dropped_files_filter_and_open_and_bad_paths_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    let skipped = harness.path("notes.txt");
    harness.fs.put(&skipped, "not pgn");
    let dir = harness.path("folder.pgn");
    harness.fs.add_dir(&dir);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    // The root handles drops through on_drop; deliver the drop payload.
    let paths = gpui::ExternalPaths(
        [path.clone(), skipped.clone(), dir.clone()]
            .into_iter()
            .collect(),
    );
    let root = handle.root(cx).expect("root");
    root.update(cx, |ws, cx| ws.on_drop(&paths, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("folder.pgn")
            || tree.contains("Der Pfad ist ein Ordner")
            || tree.contains("directory")
    );
    click_debug(&mut visual, "workspace-problem-dismiss");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let titles = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(titles.iter().all(|title| {
        !matches!(title, kingfisher_app::arrange_tabs::TabTitle::File { path, .. } if path == &skipped)
    }));
    let problem = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, _| ws.problems.len());
    assert_eq!(problem, 0);
}

fn edit_glyph_with_keys(visual: &mut VisualTestContext) {
    visual.simulate_keystrokes("right 1");
}

fn prepare_single(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.path(name);
    harness.fs.put(&path, PGN_GAME);
    path
}

async fn open_file_workspace(
    cx: &mut TestAppContext,
    harness: &Harness,
    path: PathBuf,
) -> (WindowHandle<Workspace>, VisualTestContext) {
    let launch = Launch {
        paths: vec![path],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, harness);
    draw(&mut visual);
    (handle, visual)
}

fn add_tab(visual: &mut VisualTestContext, harness: &Harness) {
    click_debug(visual, "tab-new");
    settle(visual, harness);
}

async fn open_two_games_of_same_file(
    cx: &mut TestAppContext,
    harness: &Harness,
    path: &Path,
) -> (
    WindowHandle<Workspace>,
    VisualTestContext,
    kingfisher_app::arrange_tabs::TabId,
    kingfisher_app::arrange_tabs::TabId,
) {
    harness
        .prompts
        .push_paths(Ok(Some(vec![path.to_path_buf()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, harness);
    choose_chooser_row(&mut visual, 0);
    settle(&mut visual, harness);
    let first = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("first")
    });
    harness
        .prompts
        .push_paths(Ok(Some(vec![path.to_path_buf()])));
    click_debug(&mut visual, "toolbar-open");
    settle(&mut visual, harness);
    draw(&mut visual);
    choose_chooser_row(&mut visual, 1);
    settle(&mut visual, harness);
    let second = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("second")
    });
    draw(&mut visual);
    (handle, visual, first, second)
}

fn choose_chooser_row(visual: &mut VisualTestContext, index: usize) {
    let id: &'static str = Box::leak(format!("chooser-row-{index}").into_boxed_str());
    click_debug(visual, id);
    click_debug(visual, "chooser-open");
}

fn clear_problems(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) {
    workspace_click(handle, visual, |ws, cx| {
        ws.problems.clear();
        cx.notify();
    });
}

fn click_run(visual: &mut VisualTestContext, harness: &Harness, id: &'static str) {
    click_debug(visual, id);
    harness.jobs.run_one();
    settle(visual, harness);
    draw(visual);
}

fn edit_active_comment(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    text: &str,
) {
    let text = text.to_owned();
    workspace_click(handle, visual, move |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_game_update(
            id,
            &mut |game| {
                let node = game.tree().root();
                let child = game
                    .tree()
                    .children(node)
                    .and_then(|c| c.first().copied())
                    .unwrap_or(node);
                drop(game.apply(kingfisher_domain::edit_tree::Edit::SetComment {
                    node: child,
                    text: text.clone(),
                }));
            },
            cx,
        );
    });
}

fn edit_active_tag(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) {
    workspace_click(handle, visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_game_update(
            id,
            &mut |game| {
                drop(game.apply(kingfisher_domain::edit_tree::Edit::SetTag {
                    name: "Event".to_owned(),
                    value: "Draft".to_owned(),
                }));
            },
            cx,
        );
    });
}

fn set_ready_analysis_line(harness: &Harness) {
    let snapshot = harness.analysis.last_snapshot().expect("snapshot");
    let mut state = lock(&snapshot);
    let start = state.position.clone();
    let line = analyse_line(&start);
    if let Some(engine) = state.engines.first_mut() {
        engine.enabled = true;
        engine.status = EngineStatus::Finished;
        engine.lines = ShownLines::Ready {
            position: start,
            lines: vec![line],
        };
    }
}

#[gpui::test]
async fn save_writes_changed_game_back_to_its_file_and_clears_mark(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "save.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(tree.contains("Unsaved changes"));
    assert!(tree.contains("Moves"));
    assert!(!tree.contains("Moves · unsaved"));
    assert!(harness.fs.text(&path).unwrap().contains("e4"));
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    let written = harness.fs.text(&path).unwrap();
    assert!(written.contains("{") || written.contains("$3") || written.contains("!!"));
    let root = handle.root(cx).expect("root");
    let unsaved = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().map(|tab| tab.content().is_unsaved())
    });
    assert_eq!(unsaved, Some(false));
    let clean_tree = a11y(&mut visual);
    assert!(!clean_tree.contains("•"), "{clean_tree}");
    assert!(!clean_tree.contains("Unsaved changes"), "{clean_tree}");
    assert!(!clean_tree.contains("unsaved"), "{clean_tree}");
    // Ctrl+S with nothing changed still runs a clean save.
    visual.simulate_keystrokes("ctrl-s");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn unsaved_and_file_issue_marks_stay_visible_with_accessibility_and_tooltip(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(
        &harness,
        "a-very-long-file-name-that-truncates-in-the-tab-bar.pgn",
    );
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tab = visual
        .debug_bounds(leak_tab_id(&format!("tab-{file_id}")))
        .expect("tab");
    let close = visual
        .debug_bounds(leak_tab_id(&format!("tab-close-{file_id}")))
        .expect("close");
    let mark = visual
        .debug_bounds(leak_tab_id(&format!("tab-mark-{file_id}")))
        .expect("unsaved mark");
    assert!(mark.origin.x >= tab.origin.x);
    assert!(mark.origin.x + mark.size.width <= close.origin.x);
    assert!(f32::from(mark.size.width) > 0.0);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("a-very-long-file-name-that-truncates-in-the-tab-bar.pgn · game 1"),
        "{tree}"
    );
    assert!(tree.contains("Unsaved changes"), "{tree}");
    assert!(tree.contains("This tab has unsaved changes."), "{tree}");
    visual.simulate_mouse_move(mark.center(), None, Modifiers::none());
    draw(&mut visual);
    let hovered = a11y(&mut visual);
    assert!(
        hovered.contains("This tab has unsaved changes."),
        "{hovered}"
    );

    let issue_path = path.clone();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let tab = ws.tabs.tab_mut(file_id).expect("tab");
        let game = tab.content_mut().as_game_mut().expect("game");
        game.set_file_issue(Some(kingfisher_app::locate_game::TabIssue::FileChanged {
            path: issue_path,
        }));
        ws.sync_tabs(cx);
    });
    draw(&mut visual);
    assert!(
        visual
            .debug_bounds(leak_tab_id(&format!("tab-mark-{file_id}")))
            .is_some()
    );
    let issue_tree = a11y(&mut visual);
    assert!(issue_tree.contains("File issue"), "{issue_tree}");
    assert!(
        issue_tree.contains("This tab's file is missing, changed or unreadable."),
        "{issue_tree}"
    );
}

fn leak_tab_id(id: &str) -> &'static str {
    Box::leak(id.to_owned().into_boxed_str())
}

#[gpui::test]
async fn save_as_cancels_and_reports_prompt_errors(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Ok(None));
    click_debug(&mut visual, "toolbar-save-as");
    settle(&mut visual, &harness);
    assert_eq!(harness.prompts.new_path_calls().len(), 1);
    assert_eq!(
        harness.prompts.new_path_calls()[0].1.as_deref(),
        Some("game.pgn")
    );
    harness
        .prompts
        .push_new_path(Err("dialog broke".to_owned()));
    click_debug(&mut visual, "toolbar-save-as");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn save_as_writes_a_new_file_and_asks_to_replace_on_existing_target(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    let destination = harness.path("new.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    click_debug(&mut visual, "toolbar-save-as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&destination));
    let root = handle.root(cx).expect("root");
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::File { path, .. }) if path == destination
    ));
    harness.prompts.push_new_path(Ok(Some(destination)));
    visual.simulate_keystrokes("ctrl-shift-s");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-replace");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let unsaved = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().map(|tab| tab.content().is_unsaved())
    });
    assert_eq!(unsaved, Some(false));
}

#[gpui::test]
async fn changed_elsewhere_can_cancel_or_reload_from_disk(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "changed.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, PGN_TWO);
    click_run(&mut visual, &harness, "toolbar-save");
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Overwrite") || tree.contains("changed"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_none());
    click_run(&mut visual, &harness, "toolbar-save");
    click_run(&mut visual, &harness, "dialog-choice-reload");
    let pgn = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.pgn())
    });
    assert!(pgn.unwrap_or_default().contains("Carol"));
}

#[gpui::test]
async fn changed_elsewhere_overwrite_preserves_other_games(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "overwrite.pgn");
    let (_handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, &format!("{PGN_TWO}\n{PGN_ONE}"));
    click_run(&mut visual, &harness, "toolbar-save");
    click_run(&mut visual, &harness, "dialog-choice-overwrite");
    let final_text = harness.fs.text(&path).unwrap();
    assert!(final_text.contains("Carol"));
    assert!(final_text.contains("Alice"));
}

#[gpui::test]
async fn read_only_file_offers_save_as_and_encoding_errors_offer_choices(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "readonly.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.set_read_only(&path);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("saved-elsewhere.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
    let root = handle.root(cx).expect("root");
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::File { path, .. }) if path == new_path
    ));
}

#[gpui::test]
async fn unrepresentable_character_can_convert_the_file_to_utf8(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("latin1.pgn");
    let latin1 = b"[Event \"Old\"]\n[White \"Ren\xe9\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n";
    harness.fs.put_bytes(&path, latin1);
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_active_comment(&handle, &mut visual, "smile \u{1f600}");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_run(&mut visual, &harness, "toolbar-save");
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_run(&mut visual, &harness, "dialog-choice-convert_utf8");
    let written = harness.fs.bytes(&path).expect("file rewritten");
    assert!(
        String::from_utf8(written)
            .unwrap_or_default()
            .contains("\u{1f600}")
    );
}

#[gpui::test]
async fn utf16_file_changes_offer_save_as(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "utf16.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let utf16: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain(PGN_GAME.encode_utf16().flat_map(|unit| unit.to_le_bytes()))
        .collect();
    harness.fs.put_bytes(&path, &utf16);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("utf8.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.dialogs.dialog.is_none()));
}

#[gpui::test]
async fn closing_unsaved_tab_can_cancel_or_discard_once(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "close.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_some()));
    let before = harness.fs.text(&path).unwrap();
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "dialog-choice-discard");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert_eq!(harness.fs.text(&path).unwrap(), before);
}

#[gpui::test]
async fn closing_unsaved_file_or_new_tab_saves_then_closes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "close-save.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let saved_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(saved_id).is_none()));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    edit_active_tag(&handle, &mut visual);
    advance_ui(&mut visual);
    let new_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .tab(new_id)
            .is_some_and(|t| t.content().is_unsaved())
    }));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let destination = harness.path("closed-new.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    click_debug(&mut visual, "dialog-choice-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(new_id).is_none()));
    assert!(harness.fs.is_file(&destination));
    let _ = path;
}

#[gpui::test]
async fn close_while_saving_waits_and_then_closes_the_written_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "pending-save.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    visual.simulate_keystrokes("ctrl-w");
    pump_ui(&mut visual);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_some()));
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert!(!harness.fs.text(&path).unwrap().is_empty());
}

#[gpui::test]
async fn two_tabs_of_one_file_save_back_to_back_without_losing_either(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("both.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    let (handle, mut visual, first_tab, second_tab) =
        open_two_games_of_same_file(cx, &harness, &path).await;
    let root = handle.root(cx).expect("root");
    assert_ne!(first_tab, second_tab);
    edit_active_comment(&handle, &mut visual, "second edit");
    advance_ui(&mut visual);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(first_tab, cx)
    });
    pump_ui(&mut visual);
    edit_active_comment(&handle, &mut visual, "first edit");
    advance_ui(&mut visual);
    queue_in_place_save(&handle, &mut visual, first_tab);
    queue_in_place_save(&handle, &mut visual, second_tab);
    pump_ui(&mut visual);
    assert_eq!(harness.jobs.pending(), 2);
    harness.jobs.run_next();
    harness.jobs.run_next();
    settle(&mut visual, &harness);
    let text = harness.fs.text(&path).unwrap();
    assert!(text.contains("first edit"));
    assert!(text.contains("second edit"));
    let unsaved: Vec<bool> = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.content().is_unsaved())
            .collect()
    });
    assert!(unsaved.iter().all(|value| !value));
}

#[gpui::test]
async fn quitting_asks_once_and_handles_save_discard_cancel_and_pending_saves(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "quit.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    // Window close asks and can be cancelled.
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    // Saving in flight defers quit until the save finishes, then flushes the session.
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    assert!(!cx.windows().is_empty());
    harness.jobs.run_one();
    pump_ui(&mut visual);
    // The save succeeded; quit now flushes the session in another job.
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
    assert!(harness.fs.session().is_some());
    let _ = handle;
}

#[gpui::test]
async fn quit_discard_all_closes_changed_tabs_and_flushes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "discard.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-discard_all");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn quit_save_all_writes_each_changed_file_then_closes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "saveall.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-save_all");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    // Either a second save or the quit flush is queued next.
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        settle(&mut visual, &harness);
    }
    assert_eq!(cx.windows().len(), 0);
    assert!(harness.fs.text(&path).unwrap().contains("e4"));
}

#[gpui::test]
async fn auto_save_writes_after_debounce(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "auto.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let before = harness.fs.text(&path).unwrap();
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_ne!(harness.fs.text(&path).unwrap(), before);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(!tree.contains("•"), "{tree}");
    assert!(!tree.contains("unsaved"), "{tree}");
}

#[gpui::test]
async fn auto_save_setting_can_be_disabled_and_enabled_again(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autosetting.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-auto-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("false")
    );
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.saving.auto_save_setting.enabled));
    let before = harness.fs.text(&path).unwrap();
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(2000));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    settle(&mut visual, &harness);
    assert_eq!(harness.fs.text(&path).unwrap(), before);
    click_debug(&mut visual, "toolbar-auto-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("true")
    );
}

fn session_bytes(
    harness: &Harness,
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
) -> Vec<u8> {
    harness.clock.advance(Duration::from_millis(400));
    workspace_click(handle, visual, |ws, cx| ws.tick(cx));
    pump_ui(visual);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(visual);
    }
    harness.fs.session().expect("session written")
}

async fn session_after_edit(cx: &mut TestAppContext, harness: &Harness, path: &Path) -> Vec<u8> {
    let (handle, mut visual) = open_file_workspace(cx, harness, path.to_path_buf()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, harness);
    add_tab(&mut visual, harness);
    let root = handle.root(cx).expect("root");
    let file_id = root
        .read_with(cx, |ws, _| {
            ws.tabs.tabs().iter().find_map(|tab| {
                matches!(
                    tab.title(),
                    kingfisher_app::arrange_tabs::TabTitle::File { .. }
                )
                .then_some(tab.id())
            })
        })
        .expect("file tab");
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(file_id, cx)
    });
    pump_ui(&mut visual);
    session_bytes(harness, &handle, &mut visual)
}

#[gpui::test]
async fn session_restores_tabs_selection_and_unsaved_work_after_restart(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "restore.pgn");
    let bytes = session_after_edit(cx, &harness, &path).await;
    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    let titles = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(titles.len() >= 3);
    let active_file = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().is_some_and(|tab| {
            matches!(
                tab.title(),
                kingfisher_app::arrange_tabs::TabTitle::File { .. }
            )
        })
    });
    assert!(active_file);
    let restored = root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| {
                (
                    game.selected_path(),
                    game.is_unsaved(),
                    game.cached_pgn().as_str().contains("$3")
                        || game.cached_pgn().as_str().contains("!!"),
                )
            })
    });
    let (selected, unsaved, marked) = restored.expect("materialised game");
    assert_eq!(selected, vec![0]);
    assert!(unsaved);
    assert!(marked);
    assert!(!bytes.is_empty());
}

#[gpui::test]
async fn damaged_session_is_backed_up_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(b"not a session");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let backups = harness.fs.backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].1, b"not a session");
    let root = handle.root(cx).expect("root");
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 1);
    let problems = root.read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("tabs.json.unreadable"))
    );
}

#[gpui::test]
async fn newer_session_is_backed_up_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(br#"{"version":99,"tabs":[]}"#);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let backups = harness.fs.backups();
    assert_eq!(backups.len(), 1);
    assert!(backups[0].0.to_string_lossy().contains("newer-v99"));
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems.iter().any(|p| p.message.contains("99"))
    }));
}

#[gpui::test]
async fn damaged_session_backup_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(b"not a session");
    harness.fs.fail_backup(true);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let problems = _handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("session") || p.message.contains("Sitzung"))
    );
}

#[gpui::test]
async fn unreadable_file_metadata_reports_a_file_issue(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "meta.pgn");
    let bytes = session_after_edit(cx, &harness, &path).await;
    assert!(!bytes.is_empty());
    harness.fs.fail_meta(true);
    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let message = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .map(|p| p.message.clone())
            .collect::<Vec<_>>()
            .join(" ")
    });
    assert!(message.contains("cannot be read") || message.contains("gelesen"));
}

#[gpui::test]
async fn session_write_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.fail_session_read(true);
    let path = prepare_single(&harness, "writefail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.iter().any(|p| {
        p.message.contains("could not be restored") || p.message.contains("session")
    })));
    clear_problems(&handle, &mut visual);
    harness.fs.fail_session_read(false);
    harness.fs.fail_session_write(true);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(400));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("could not be saved"))
    }));
}

#[gpui::test]
async fn quit_flush_failure_keeps_window_open_and_retries(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "flushfail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);
    harness.fs.fail_session_write(true);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-discard_all");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    assert_eq!(cx.windows().len(), 1);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("not be saved") || tree.contains("nicht gespeichert"));
    assert!(tree.contains("Quit anyway"));
    assert!(tree.contains("Try again"));
    harness.fs.fail_session_write(false);
    click_debug(&mut visual, "dialog-choice-retry");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn restore_reports_file_problems_and_missing_files_for_pending_tabs(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "missing-later.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    session_bytes(&harness, &handle, &mut visual);
    harness.fs.remove(&path);
    let restarted = harness.restarted();
    let (handle2, mut visual2) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
    let root2 = handle2.root(cx).expect("root2");
    assert!(root2.read_with(cx, |ws, _| ws.problems.iter().any(
        |p| p.message.contains("missing")
            || p.message.contains("fehlt")
            || p.message.contains("tabs.json")
    )));
    let len = root2.read_with(cx, |ws, _| ws.tabs.len());
    assert!(len >= 2);
    // Close decision for the missing file asks once with save/discard/cancel.
    workspace_click(&handle2, &mut visual2, |ws, cx| {
        if let Some(id) = ws.tabs.active() {
            ws.request_close_tab(id, Some(id), cx);
        }
    });
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual2);
    assert!(tree.contains("Discard") || tree.contains("Verwerfen"));
    visual2.simulate_keystrokes("escape");
    settle(&mut visual2, &restarted);
}

#[gpui::test]
async fn launch_messages_and_startup_problems_fill_the_notice_queue(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("missing.pgn");
    let mut services = harness.services_with(
        Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>,
        Launch {
            paths: vec![path.clone(), harness.path("extra.pgn")],
            links: Vec::new(),
            errors: vec![OpenGameError::UnsupportedUrl(
                "https://example.com".to_owned(),
            )],
        },
    );
    services.workspace.startup_problems = vec![
        super::StartupProblem::ChoiceStoreUnavailable,
        super::StartupProblem::ChoiceFileMoved(PathBuf::from("choices.json.unreadable-1")),
        super::StartupProblem::ChoiceNewerFormat(7),
        super::StartupProblem::DataFolderUnavailable(PathBuf::from("/no/such/folder")),
    ];
    let path2 = harness.path("extra.pgn");
    harness.fs.put(&path2, PGN_TWO);
    let (_handle, mut visual) = open_workspace(cx, services).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let mut dismissed = 0;
    loop {
        draw(&mut visual);
        if visual.debug_bounds("workspace-problem-dismiss").is_none() {
            break;
        }
        click_debug(&mut visual, "workspace-problem-dismiss");
        settle(&mut visual, &harness);
        dismissed += 1;
        if dismissed > 10 {
            break;
        }
    }
    assert!(dismissed >= 5);
}

fn seed_installed_engines(harness: &Harness, engines: &[(&str, &str)]) {
    let mut installed = InstalledEngines::default();
    for (path, name) in engines {
        installed
            .add(EngineBinary::new(*path), name)
            .expect("seed engine");
    }
    installed
        .save(harness.choices.as_ref())
        .expect("seed store");
}

fn open_empty_game(
    visual: &mut VisualTestContext,
    harness: &Harness,
    _handle: &WindowHandle<Workspace>,
) {
    draw(visual);
    click_debug(visual, "start-new-game");
    settle(visual, harness);
    draw(visual);
}

fn press_install(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    harness: &Harness,
) {
    workspace_click(handle, visual, |ws, cx| {
        if let Some(id) = ws.tabs.active() {
            ws.on_analysis_event(
                id,
                crate::analyse_position::AnalysisEvent::InstallEngine,
                cx,
            );
        }
    });
    pump_ui(visual);
    settle(visual, harness);
}

#[gpui::test]
async fn installing_an_engine_adds_it_to_the_stored_list_and_restarts_analysis(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    assert!(visual.debug_bounds("analysis-no-engines").is_some());
    let engine_path = PathBuf::from("/engines/stockfish");
    harness.prompts.push_paths(Ok(Some(vec![engine_path])));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.analysis.starts(), 2);
    let engine_id = stable_engine_id(Path::new("/engines/stockfish"));
    assert_eq!(harness.analysis.last_engine_ids(), vec![engine_id.clone()]);
    let stored = harness.choices.read(INSTALLED_ENGINES_KEY).expect("stored");
    assert!(stored.contains("/engines/stockfish"));
    let card_id: &'static str = Box::leak(format!("analysis-engine-{engine_id}").into_boxed_str());
    let switch_id: &'static str =
        Box::leak(format!("analysis-switch-{engine_id}").into_boxed_str());
    assert!(visual.debug_bounds(card_id).is_some());
    click_debug(&mut visual, switch_id);
    settle(&mut visual, &harness);
    let snap = harness.analysis.last_snapshot().expect("snapshot");
    assert!(lock(&snap).engines[0].enabled);
    draw(&mut visual);
    let copied = |visual: &mut VisualTestContext| {
        settle(visual, &harness);
        visual.read_from_clipboard().and_then(|item| item.text())
    };
    let copy: &'static str = Box::leak(format!("analysis-copy-log-{engine_id}").into_boxed_str());
    click_debug(&mut visual, copy);
    let log = Some(format!("< info string {engine_id}\n"));
    assert_eq!(copied(&mut visual), log);
    click_debug(&mut visual, switch_id);
    settle(&mut visual, &harness);
    assert!(!lock(&snap).engines[0].enabled);
    draw(&mut visual);
    click_debug(&mut visual, copy);
    assert_eq!(
        copied(&mut visual),
        log,
        "nothing to copy keeps the clipboard"
    );
}

#[gpui::test]
async fn installing_engines_deduplicates_and_reports_prompt_problems(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let first = PathBuf::from("/engines/stockfish");
    harness.prompts.push_paths(Ok(Some(vec![first.clone()])));
    press_install(&handle, &mut visual, &harness);
    let starts_before = harness.analysis.starts();
    harness.prompts.push_paths(Ok(Some(vec![first])));
    press_install(&handle, &mut visual, &harness);
    assert_eq!(harness.analysis.starts(), starts_before);
    let second = PathBuf::from("/other/stockfish");
    harness
        .prompts
        .push_paths(Ok(Some(vec![second, PathBuf::new()])));
    press_install(&handle, &mut visual, &harness);
    let ids = harness.analysis.last_engine_ids();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    harness.prompts.push_paths(Err("no dialog".to_owned()));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    clear_problems(&handle, &mut visual);
    harness.prompts.push_paths(Ok(None));
    press_install(&handle, &mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn stored_engines_are_loaded_and_an_invalid_list_is_reset_with_a_report(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/lc0", "Leela")]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    assert_eq!(
        harness.analysis.last_engine_ids(),
        vec![stable_engine_id(Path::new("/engines/lc0"))]
    );
    // Invalid JSON resets to the default and reports the reset.
    let harness2 = Harness::new();
    harness2
        .choices
        .write(INSTALLED_ENGINES_KEY, "\"broken\"")
        .expect("seed broken engine list");
    let (handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
    let root2 = handle2.root(cx).expect("root2");
    assert!(root2.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    assert!(root2.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("engine") || p.message.contains("Engine"))
    }));
}

fn analyse_line(start: &Chess) -> SearchLine {
    let mut position = start.clone();
    let mut pv: Vec<Move> = Vec::new();
    for text in ["d2d4", "g8f6"] {
        let parsed: UciMove = text.parse().expect("uci");
        let mv = parsed.to_move(&position).expect("legal");
        let next = position.clone().play(mv).expect("play");
        pv.push(mv);
        position = next;
    }
    SearchLine {
        multipv: MultiPv::new(1).expect("multipv"),
        depth: 20,
        seldepth: 24,
        nodes: 1000,
        nps: 500,
        hashfull: 0,
        tbhits: 0,
        time: Duration::from_millis(100),
        score: Score::Centipawns(35),
        bound: ScoreBound::Exact,
        wdl: None,
        pv,
    }
}

#[gpui::test]
async fn clicking_an_analysis_line_plays_moves_updates_eval_and_arrows(cx: &mut TestAppContext) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/stockfish", "Stockfish 17.1")]);
    let path = prepare_single(&harness, "analyse.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    set_ready_analysis_line(&harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.refresh_analysis(id, cx);
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("eval-bar").is_some());
    let root = handle.root(cx).expect("root");
    let score = root.read_with(cx, |ws, _| {
        ws.active
            .analysis
            .as_ref()
            .and_then(|a| a.eval.read_with(cx, |bar, _| bar.score()))
    });
    assert_eq!(score, Some(Score::Centipawns(35)));
    let token_id: &'static str = Box::leak(
        format!(
            "analysis-token-{}-0-1",
            stable_engine_id(Path::new("/engines/stockfish"))
        )
        .into_boxed_str(),
    );
    click_debug(&mut visual, token_id);
    settle(&mut visual, &harness);
    let selected = root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.selected_path())
    });
    assert_eq!(selected, Some(vec![0, 0]));
    // The whole line up to the clicked move is one undo step.
    workspace_click(&handle, &mut visual, |ws, _| {
        let id = ws.tabs.active().expect("active");
        let game = ws
            .tabs
            .tab_mut(id)
            .and_then(|tab| tab.content_mut().as_game_mut())
            .expect("game");
        assert!(game.undo());
        assert_eq!(game.selected_path(), Vec::<usize>::new());
    });
}

#[gpui::test]
async fn unknown_analysis_engine_actions_return_errors(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let result = workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_analysis_action(
            id,
            &crate::analyse_position::AnalysisAction::SetEngineEnabled {
                engine: EngineId::new("absent"),
                enabled: true,
            },
            cx,
        )
    });
    assert!(result.is_err());
}

#[gpui::test]
async fn switching_tabs_or_closing_stops_the_analysis_and_start_failure_is_reported(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.starts(), 1);
    assert_eq!(harness.analysis.drop_count(), 0);
    // Switching to another game tab drops the old analysis (and its engine control).
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.starts(), 2);
    assert_eq!(harness.analysis.drop_count(), 1);
    // Closing during analysis start stops that analysis too.
    let root = handle.root(cx).expect("root");
    let active = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(active, Some(active), cx)
    });
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.drop_count(), 2);
    // A failing analysis start is shown as a problem notice.
    harness.analysis.set_fail(true);
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let problems = root.read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("Analysis could not start"))
    );
}

#[gpui::test]
async fn tab_bar_keyboard_switches_and_reorders_tabs(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let root = handle.root(cx).expect("root");
    let ids = tab_ids(&handle, cx);
    assert_eq!(ids.len(), 4);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[3]));
    visual.simulate_keystrokes("ctrl-tab");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[0]));
    visual.simulate_keystrokes("ctrl-shift-tab ctrl-2");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[1]));
    visual.simulate_keystrokes("ctrl-shift-right");
    settle(&mut visual, &harness);
    assert_eq!(tab_ids(&handle, cx), vec![ids[0], ids[2], ids[1], ids[3]]);
    visual.simulate_keystrokes("ctrl-shift-left");
    settle(&mut visual, &harness);
    assert_eq!(tab_ids(&handle, cx), ids);
}

#[gpui::test]
async fn tab_bar_keyboard_closes_and_reopens_a_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let root = handle.root(cx).expect("root");
    let ids = tab_ids(&handle, cx);
    visual.simulate_keystrokes("ctrl-2 ctrl-w");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(ids[1]).is_none()));
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 4);
    let reopened = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    assert_ne!(reopened, ids[1]);
}

fn queue_in_place_save(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    tab_id: kingfisher_app::arrange_tabs::TabId,
) {
    workspace_click(handle, visual, move |ws, cx| {
        ws.start_manual_save(
            super::SaveTask {
                tab_id,
                request: ws.build_in_place_request(tab_id).expect("request"),
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        );
    });
}

fn tab_ids(
    handle: &WindowHandle<Workspace>,
    cx: &mut TestAppContext,
) -> Vec<kingfisher_app::arrange_tabs::TabId> {
    handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    })
}

#[gpui::test]
async fn tab_bar_mouse_close_middle_drag_and_scrolling(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let ids: Vec<_> = root.read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    draw(&mut visual);
    let close_id = format!("tab-close-{}", ids[0]);
    click_debug(&mut visual, Box::leak(close_id.into_boxed_str()));
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(ids[0]).is_none()));
    let victim = root
        .read_with(cx, |ws, _| ws.tabs.tabs().first().map(|tab| tab.id()))
        .expect("tab");
    draw(&mut visual);
    let bounds = visual
        .debug_bounds(Box::leak(format!("tab-{victim}").into_boxed_str()))
        .expect("tab bounds");
    visual.simulate_mouse_down(bounds.center(), MouseButton::Middle, Modifiers::none());
    visual.simulate_mouse_up(bounds.center(), MouseButton::Middle, Modifiers::none());
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(victim).is_none()));
    drag_first_tab_onto_second(&handle, &mut visual, cx, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("tab-strip").is_some());
    assert!(visual.debug_bounds("tab-new").is_some());
}

fn drag_first_tab_onto_second(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    cx: &mut TestAppContext,
    harness: &Harness,
) {
    draw(visual);
    let ordered: Vec<_> = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    let first = visual
        .debug_bounds(Box::leak(format!("tab-{}", ordered[0]).into_boxed_str()))
        .expect("first tab");
    let second = visual
        .debug_bounds(Box::leak(format!("tab-{}", ordered[1]).into_boxed_str()))
        .expect("second tab");
    visual.simulate_mouse_down(first.center(), MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_move(second.center(), Some(MouseButton::Left), Modifiers::none());
    visual.simulate_mouse_up(second.center(), MouseButton::Left, Modifiers::none());
    pump_ui(visual);
    settle(visual, harness);
    let reordered: Vec<_> = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    assert_eq!(reordered[0], ordered[1]);
}

#[gpui::test]
async fn dropping_two_hundred_single_game_files_opens_them_without_hanging(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let mut paths = Vec::new();
    for index in 0..200 {
        let path = harness.path(&format!("drop-{index}.pgn"));
        harness.fs.put(&path, PGN_ONE);
        paths.push(path);
    }
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let dropped = gpui::ExternalPaths(paths.into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_none());
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        201
    );
}

#[gpui::test]
async fn file_deleted_between_listing_and_opening_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("gone.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    harness.fs.remove(&path);
    choose_chooser_row(&mut visual, 0);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let root = handle.root(cx).expect("root");
    let message = root
        .read_with(cx, |ws, _| ws.problems.front().map(|p| p.message.clone()))
        .unwrap_or_default();
    assert!(message.contains("missing") || message.contains("fehlt"));
}

struct FailWritesStore {
    inner: MemoryStore,
    fail: AtomicBool,
}

impl FailWritesStore {
    fn new() -> Self {
        Self {
            inner: MemoryStore::new(),
            fail: AtomicBool::new(true),
        }
    }

    fn allowing() -> Self {
        Self {
            inner: MemoryStore::new(),
            fail: AtomicBool::new(false),
        }
    }

    fn fail(&self) {
        self.fail.store(true, Ordering::SeqCst);
    }

    fn allow(&self) {
        self.fail.store(false, Ordering::SeqCst);
    }
}

impl ChoiceStore for FailWritesStore {
    fn read(&self, key: &str) -> Option<String> {
        self.inner.read(key)
    }

    fn write(&self, key: &str, json: &str) -> Result<(), StoreError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(StoreError::ReadOnly);
        }
        self.inner.write(key, json)
    }
}

#[gpui::test]
async fn store_write_failures_are_reported_for_recent_autosave_and_engines(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::new());
    let path = prepare_single(&harness, "storefail.pgn");
    let launch = Launch {
        paths: vec![path],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&store) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("setting") || p.message.contains("Einstellung"))
    }));
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-auto-save");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    add_tab(&mut visual, &harness);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/x/e")])));
    press_install(&handle, &mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    // Saving the network permission reports store failures and dropped jobs.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::SetNetworkAllowed(false),
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::SetNetworkAllowed(true),
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    store.allow();
}

#[gpui::test]
async fn missing_game_during_save_offers_save_as(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "lost.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-overwrite");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("recovered.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
}

#[gpui::test]
async fn auto_save_conflict_shows_a_dialog_and_write_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autoconflict.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, &format!("{PGN_GAME}\n{PGN_ONE}"));
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-overwrite");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let written = harness.fs.text(&path).unwrap();
    assert!(written.contains("Garry") && written.contains("Alice"));
    clear_problems(&handle, &mut visual);
    harness.fs.fail_save_write(true);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("Could not write"))
    }));
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn manual_save_io_failure_is_reported_and_tab_stays_unsaved(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "iofail.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.fail_save_write(true);
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("Could not write"))
    }));
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .is_some_and(|tab| tab.content().is_unsaved())
    }));
}

#[gpui::test]
async fn recent_files_load_show_and_missing_entries_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "recent.pgn");
    harness
        .choices
        .write(
            kingfisher_app::open_game::RECENT_KEY,
            &format!("[\"{}\"]", path.display()),
        )
        .expect("recent");
    harness
        .choices
        .write(kingfisher_app::save_game::AUTO_SAVE_KEY, "false")
        .expect("autosave");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(visual.debug_bounds("start-recent-0").is_some());
    assert!(!root.read_with(cx, |ws, _| ws.saving.auto_save_setting.enabled));
    click_debug(&mut visual, "start-recent-0");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    // Remove the file and click a missing recent entry -> notice.
    let harness2 = Harness::new();
    let missing = harness2.path("gone.pgn");
    harness2
        .choices
        .write(
            kingfisher_app::open_game::RECENT_KEY,
            &format!("[\"{}\"]", missing.display()),
        )
        .expect("recent");
    let (_handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    click_debug(&mut visual2, "start-recent-0");
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn invalid_stored_choices_are_reset_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness
        .choices
        .write(kingfisher_app::open_game::RECENT_KEY, "\"broken\"")
        .expect("recent");
    harness
        .choices
        .write(kingfisher_app::save_game::AUTO_SAVE_KEY, "\"broken\"")
        .expect("autosave");
    harness
        .choices
        .write(
            kingfisher_app::remember_window::SIDEBAR_VISIBLE_KEY,
            "\"broken\"",
        )
        .expect("sidebar");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.len()) >= 3);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn chooser_cancel_and_invalid_choice_are_ignored(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("two.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_chooser_event(crate::open_game::ChooserEvent::Choose(vec![99]), cx);
    });
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 1);
    harness.prompts.push_paths(Ok(None));
    let _ = handle;
}

#[gpui::test]
async fn keyboard_quit_and_empty_shortcuts_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    // Number beyond the tab count does nothing.
    visual.simulate_keystrokes("ctrl-9");
    settle(&mut visual, &harness);
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        1
    );
    // Reopen with no closed tabs is safe.
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    // Plain modifiers not handled by the workspace fall through.
    visual.simulate_keystrokes("ctrl-z");
    settle(&mut visual, &harness);
    // Ctrl+Q on a clean window flushes and closes.
    visual.simulate_keystrokes("ctrl-q");
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

fn assert_problem(problem: &crate::report_problem::Problem) {
    assert!(!problem.message.is_empty() && !problem.action.is_empty());
}

#[test]
fn open_errors_translate_for_every_variant() {
    use super::report_problems::open_error_problem;
    use kingfisher_app::open_game::OpenGameError;
    let language = Language::English;
    let errors = [
        OpenGameError::NotFound(PathBuf::from("/a")),
        OpenGameError::IsDirectory(PathBuf::from("/b")),
        OpenGameError::NotAFile(PathBuf::from("/c")),
        OpenGameError::PermissionDenied(PathBuf::from("/d")),
        OpenGameError::TooLarge {
            path: PathBuf::from("/e"),
            size: 99,
        },
        OpenGameError::Utf16(PathBuf::from("/g")),
        OpenGameError::GameOutOfRange { index: 1, count: 2 },
        OpenGameError::UnsupportedUrl("ftp://x".to_owned()),
        OpenGameError::InvalidPath("bad".to_owned()),
        OpenGameError::Io {
            path: PathBuf::from("/h"),
            source: std::io::Error::other("x"),
        },
    ];
    for error in errors {
        assert_problem(&open_error_problem(language, &error));
    }
}

fn open_comment_and_type(visual: &mut VisualTestContext, text: &str) {
    visual.simulate_keystrokes("right d");
    visual.simulate_input(text);
    visual.run_until_parked();
}

fn game_pgn(
    handle: &WindowHandle<Workspace>,
    cx: &mut TestAppContext,
    tab_id: kingfisher_app::arrange_tabs::TabId,
) -> String {
    handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.pgn())
            .unwrap_or_default()
    })
}

#[gpui::test]
async fn open_comments_are_finished_before_save_as_switch_close_reopen_quit_and_drop(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "comments.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });

    // Save
    open_comment_and_type(&mut visual, "offen");
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.text(&path).unwrap().contains("offen"));
    assert!(visual.debug_bounds("edit-comment-editor").is_none());

    // Save as
    visual.simulate_keystrokes("right d");
    visual.simulate_input("gesichert");
    visual.run_until_parked();
    let destination = harness.path("comment-copy.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save-as");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.text(&destination).unwrap().contains("gesichert"));
    draw(&mut visual);
    pump_ui(&mut visual);

    // Switch tabs
    visual.simulate_keystrokes("right d");
    visual.simulate_input("wechsel");
    visual.run_until_parked();
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, file_id).contains("wechsel"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(file_id, cx)
    });
    pump_ui(&mut visual);
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("tabwechsel");
    visual.run_until_parked();
    visual.simulate_keystrokes("ctrl-tab");
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, file_id).contains("tabwechsel"));

    // Close and reopen
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(file_id, cx)
    });
    pump_ui(&mut visual);
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("wieder");
    visual.run_until_parked();
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    assert!(game_pgn(&handle, cx, file_id).contains("wieder"));
    click_debug(&mut visual, "dialog-choice-discard");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().any(|tab| {
            tab.content()
                .as_game()
                .is_some_and(|game| game.pgn().contains("wieder"))
        })
    }));

    // Quit
    let active = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("active")
    });
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("beenden");
    visual.run_until_parked();
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    assert!(game_pgn(&handle, cx, active).contains("beenden"));
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);

    // Drop another file while a comment is open
    let dropped = harness.path("dropped.pgn");
    harness.fs.put(&dropped, PGN_ONE);
    draw(&mut visual);
    visual.simulate_keystrokes("right d");
    visual.simulate_input("fallen");
    visual.run_until_parked();
    let paths = gpui::ExternalPaths([dropped].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&paths, cx));
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, active).contains("fallen"));
}

#[gpui::test]
async fn session_write_failure_can_be_cancelled_or_quit_anyway(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "quit-cancel.pgn");
    let (_handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    harness.fs.fail_session_write(true);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 1);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-quit_anyway");
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn panicking_or_dropped_jobs_release_saving_counts_and_report_typed_failures(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "job-fail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    clear_problems(&handle, &mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.jobs.drop_next_job();
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(!root.read_with(cx, |ws, _| ws.saving.any_saving()));
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn spawning_work_that_panics_still_calls_done_with_a_typed_failure(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let seen = Arc::new(Mutex::new(None));
    let target = Arc::clone(&seen);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.spawn_job(
            cx,
            || -> () { panic!("test job panic") },
            move |_, result, _| {
                *lock(&target) = Some(result);
            },
        );
    });
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(*lock(&seen), Some(Err(super::JobFailure::Panicked)));
}

#[gpui::test]
async fn auto_save_job_panic_clears_saving_and_pauses_retries(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "auto-panic.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.jobs.drop_next_job();
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.saving.any_saving()));
    assert!(root.read_with(cx, |ws, _| {
        ws.saving.auto_savers.values().all(|auto| auto.is_paused())
    }));
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn recent_files_are_updated_immediately_and_written_in_order(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let first = harness.path("first-recent.pgn");
    let second = harness.path("second-recent.pgn");
    harness.fs.put(&first, PGN_ONE);
    harness.fs.put(&second, PGN_TWO);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let dropped = gpui::ExternalPaths([first.clone(), second.clone()].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    harness.jobs.run_one();
    visual.run_until_parked();
    harness.jobs.run_one();
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let root = handle.root(cx).expect("root");
    let entries = root.read_with(cx, |ws, _| {
        ws.recent
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(entries, vec![second.clone(), first.clone()]);
    assert!(
        harness
            .choices
            .read(kingfisher_app::open_game::RECENT_KEY)
            .is_none()
    );
    while harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .is_none()
    {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    let first_write = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .expect("first recent write");
    assert!(first_write.contains("first-recent.pgn"));
    assert!(!first_write.contains("second-recent.pgn"));
    while !harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .is_some_and(|value| value.contains("second-recent.pgn"))
    {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    let final_write = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .expect("second recent write");
    let second_pos = final_write.find("second-recent.pgn").expect("second");
    let first_pos = final_write.find("first-recent.pgn").expect("first");
    assert!(second_pos < first_pos);
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn idle_window_does_not_wake_the_clock_and_timers_follow_deadlines(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let idle_calls = harness.clock.calls();
    visual.executor().advance_clock(Duration::from_secs(5));
    visual.run_until_parked();
    assert_eq!(harness.clock.calls(), idle_calls);

    let path = prepare_single(&harness, "deadline.pgn");
    let (handle2, mut visual2) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual2);
    settle(&mut visual2, &harness);
    let calls = harness.clock.calls();
    visual2.executor().advance_clock(Duration::from_millis(299));
    visual2.run_until_parked();
    assert_eq!(harness.clock.calls(), calls);
    harness.clock.advance(Duration::from_millis(300));
    visual2.executor().advance_clock(Duration::from_millis(1));
    visual2.run_until_parked();
    assert!(harness.clock.calls() > calls);
    assert_eq!(harness.jobs.pending(), 1);
    let before = harness.fs.text(&path).unwrap_or_default();
    settle(&mut visual2, &harness);
    assert_eq!(harness.fs.text(&path).unwrap_or_default(), before);
    harness.clock.advance(Duration::from_millis(700));
    visual2.executor().advance_clock(Duration::from_millis(700));
    visual2.run_until_parked();
    assert!(harness.jobs.pending() > 0);
    settle(&mut visual2, &harness);
    assert_ne!(harness.fs.text(&path).unwrap_or_default(), before);
    drop((handle, handle2, visual));
}

#[gpui::test]
async fn choosing_an_engine_rejects_non_uci_files_and_keeps_the_uci_name(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let bad = PathBuf::from("/engines/not-uci.txt");
    harness.probe.set(&bad, Err(EngineError::NotAnEngine));
    harness.prompts.push_paths(Ok(Some(vec![bad])));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.analysis.starts(), 1);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.install_flow.engines().is_empty())
    );
    let tree = a11y(&mut visual);
    assert!(tree.contains("not a UCI") || tree.contains("not be an engine"));
    clear_problems(&handle, &mut visual);
    let good = PathBuf::from("/engines/stockfish");
    harness.probe.set(&good, Ok("Stockfish 17.1"));
    harness.prompts.push_paths(Ok(Some(vec![good])));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    let snapshot = harness.analysis.last_snapshot().expect("snapshot");
    assert_eq!(lock(&snapshot).engines[0].name, "Stockfish 17.1");
    let tree = a11y(&mut visual);
    assert!(tree.contains("Engine Stockfish 17.1"), "{tree}");
}

#[gpui::test]
async fn restored_missing_engine_path_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/gone", "Gone Engine")]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let message = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .map(|problem| problem.message.clone())
            .collect::<Vec<_>>()
            .join(" ")
    });
    assert!(message.contains("/engines/gone"), "{message}");
}

#[gpui::test]
async fn ctrl_tab_switches_rendered_tabs_and_digits_clamp_from_real_focus(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "cycle.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("start-page").is_none());
    // Put focus where a person has it: on the board inside the game view.
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    visual.simulate_click(board.center(), Modifiers::none());
    pump_ui(&mut visual);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-tab");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    assert!(visual.debug_bounds("edit-game-view").is_none());
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    visual.simulate_keystrokes("ctrl-shift-tab");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(file_id));
    visual.simulate_keystrokes("ctrl-1");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    visual.simulate_keystrokes("alt-9");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(file_id));
    visual.simulate_keystrokes("ctrl-1 alt-5");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    visual.simulate_keystrokes("ctrl-1");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("ctrl-pagedown ctrl-pageup");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
}

#[gpui::test]
async fn ctrl_t_opens_start_and_global_shortcuts_work_from_every_focus(cx: &mut TestAppContext) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/stockfish", "Stockfish 17.1")]);
    let path = prepare_single(&harness, "shortcut.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    draw(&mut visual);
    // Move list focus: Ctrl+T opens a start tab.
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    // Start page focus: Ctrl+digit switches tabs, Ctrl+N starts a game.
    let file_position = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .position(|tab| tab.id() == file_id)
            .expect("file position")
            + 1
    });
    let shortcut = format!("ctrl-{file_position}");
    visual.simulate_keystrokes(&shortcut);
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(file_id));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let game_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("game")
    });
    assert_ne!(game_id, file_id);
    // Board focus: click the board, then Ctrl+T opens a start tab.
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    visual.simulate_click(board.center(), Modifiers::none());
    pump_ui(&mut visual);
    let list_focus = root.read_with(cx, |ws, cx| {
        ws.active
            .view
            .as_ref()
            .map(|(_, view)| view.read(cx).focus_handle(cx))
            .expect("view focus")
    });
    let focused = handle
        .update(&mut visual, |_, window, cx| window.focused(cx))
        .expect("window");
    assert_ne!(focused, Some(list_focus));
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    // Analysis line focus: Ctrl+digit activates the file tab.
    let shortcut = format!("ctrl-{file_position}");
    visual.simulate_keystrokes(&shortcut);
    settle(&mut visual, &harness);
    set_ready_analysis_line(&harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.refresh_analysis(file_id, cx);
    });
    draw(&mut visual);
    let token_id: &'static str = Box::leak(
        format!(
            "analysis-token-{}-0-1",
            stable_engine_id(Path::new("/engines/stockfish"))
        )
        .into_boxed_str(),
    );
    let token = visual.debug_bounds(token_id).expect("token");
    visual.simulate_click(token.center(), Modifiers::none());
    pump_ui(&mut visual);
    let line_focused = handle
        .update(&mut visual, |ws, window, cx| {
            ws.active
                .analysis
                .as_ref()
                .is_some_and(|analysis| analysis.view.read(cx).line_focused(window, cx))
        })
        .expect("window");
    assert!(line_focused);
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::Start)
        )
    }));
    // Comment focus: Ctrl+S saves the finished comment from inside the text field.
    let shortcut = format!("ctrl-{file_position}");
    visual.simulate_keystrokes(&shortcut);
    settle(&mut visual, &harness);
    draw(&mut visual);
    open_comment_and_type(&mut visual, "fokus");
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(game_pgn(&handle, cx, file_id).contains("fokus"));
    // Start page focus: Ctrl+N opens a game directly.
    visual.simulate_keystrokes("ctrl-t");
    settle(&mut visual, &harness);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        matches!(
            ws.tabs.active_tab().map(|tab| tab.title()),
            Some(kingfisher_app::arrange_tabs::TabTitle::NewGame)
        )
    }));
}

#[gpui::test]
async fn chooser_opens_single_files_directly_groups_others_filters_and_multiselects(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let single = harness.path("single.pgn");
    harness.fs.put(&single, PGN_ONE);
    let multi_a = harness.path("multi-a.pgn");
    let multi_a_text = "[Event \"Alpha Event\"]\n[White \"A1\"]\n[Black \"B1\"]\n[Date \"2020.01.02\"]\n[Result \"1-0\"]\n\n1. e4 *\n\n[Event \"Beta Event\"]\n[White \"A2\"]\n[Black \"B2\"]\n[Date \"2021.02.03\"]\n[Result \"0-1\"]\n\n1. d4 *\n\n";
    harness.fs.put(&multi_a, multi_a_text);
    let multi_b = harness.path("multi-b.pgn");
    let multi_b_text = "[Event \"Gamma Event\"]\n[White \"C1\"]\n[Black \"D1\"]\n[Date \"2022.03.04\"]\n[Result \"1/2-1/2\"]\n\n1. c4 *\n\n[Event \"Delta Event\"]\n[White \"C2\"]\n[Black \"D2\"]\n[Date \"2023.04.05\"]\n[Result \"*\"]\n\n1. f4 *\n\n";
    harness.fs.put(&multi_b, multi_b_text);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let paths = gpui::ExternalPaths(
        [single.clone(), multi_a.clone(), multi_b.clone()]
            .into_iter()
            .collect(),
    );
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&paths, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.tabs.tabs().iter().any(|tab| {
        tab.title()
            == kingfisher_app::arrange_tabs::TabTitle::File {
                path: single.clone(),
                index: 0,
            }
    })));
    assert!(visual.debug_bounds("game-chooser").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("multi-a.pgn") && tree.contains("multi-b.pgn"));
    assert!(tree.contains("Alpha Event") && tree.contains("2020.01.02") && tree.contains("1-0"));
    assert!(
        tree.contains("Gamma Event") && tree.contains("2022.03.04") && tree.contains("1/2-1/2")
    );
    assert!(tree.find("multi-a.pgn") < tree.find("multi-b.pgn"));
    let header = visual
        .debug_bounds("chooser-group-0")
        .expect("group heading");
    visual.update(|window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(1000.0), gpui::px(1000.0)), cx)
    });
    draw(&mut visual);
    visual.update(|window, cx| window.simulate_mouse_move(header.center(), cx));
    draw(&mut visual);
    assert!(visual.debug_bounds("chooser-path-tooltip").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains(&multi_a.to_string_lossy().into_owned()));
    visual.update(|window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(1000.0), gpui::px(1000.0)), cx)
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("chooser-path-tooltip").is_none());
    // Select row 0 and Ctrl-click row 2, then open both.
    let before = root.read_with(cx, |ws, _| ws.tabs.len());
    let row0 = visual.debug_bounds("chooser-row-0").expect("row0");
    visual.simulate_click(row0.center(), Modifiers::none());
    pump_ui(&mut visual);
    let row1 = visual.debug_bounds("chooser-row-1").expect("row1");
    visual.simulate_click(
        row1.center(),
        Modifiers {
            control: true,
            ..Modifiers::none()
        },
    );
    pump_ui(&mut visual);
    click_debug(&mut visual, "chooser-open");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), before + 2);
    assert!(visual.debug_bounds("game-chooser").is_none());
    // Open another multi-game file and select a Shift range.
    harness.prompts.push_paths(Ok(Some(vec![multi_b.clone()])));
    click_debug(&mut visual, "toolbar-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let before_range = root.read_with(cx, |ws, _| ws.tabs.len());
    let again0 = visual.debug_bounds("chooser-row-0").expect("range row0");
    visual.simulate_click(again0.center(), Modifiers::none());
    pump_ui(&mut visual);
    let again1 = visual.debug_bounds("chooser-row-1").expect("range row1");
    visual.simulate_click(
        again1.center(),
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    pump_ui(&mut visual);
    click_debug(&mut visual, "chooser-open");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), before_range + 2);
}

#[gpui::test]
async fn chooser_filter_narrows_rows_and_enter_opens_the_match(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("filter.pgn");
    let text = format!("{PGN_ONE}\n{PGN_TWO}\n{PGN_ONE}");
    harness.fs.put(&path, &text);
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "text-input-root");
    visual.simulate_input("Carol");
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("chooser-row-0").is_none());
    assert!(visual.debug_bounds("chooser-row-1").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Carol") && !tree.contains("Alice"));
    click_debug(&mut visual, "chooser-row-1");
    click_debug(&mut visual, "chooser-open");
    settle(&mut visual, &harness);
    let index = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        match ws.tabs.active_tab().map(|tab| tab.title()) {
            Some(kingfisher_app::arrange_tabs::TabTitle::File { index, .. }) => index,
            _ => 99,
        }
    });
    assert_eq!(index, 1);
}

#[gpui::test]
async fn conflict_dialog_describes_choices_focuses_save_as_and_uses_real_plurals(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "conflict.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, PGN_TWO);
    click_run(&mut visual, &harness, "toolbar-save");
    let tree = a11y(&mut visual);
    assert!(tree.contains("Save as…"));
    assert!(tree.contains("Overwrites the file") || tree.contains("Überschreibt"));
    assert!(tree.contains("Discards your changes") || tree.contains("Verwirft"));
    assert!(tree.contains("Saves your game") || tree.contains("Speichert"));
    let focused = handle.update(&mut visual, |ws, window, cx| {
        let dialog = ws.decision_dialog.read(cx);
        assert_eq!(dialog.preferred_choice(), Some("save_as"));
        dialog.focus_handle(cx).is_focused(window)
    });
    assert!(focused.expect("window"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("1 tab has") || tree.contains("1 Tab hat"),
        "singular quit message missing: {tree}"
    );
    assert!(!tree.contains("1 tab(s)") && !tree.contains("1 Tab(s)"));
    let _ = handle;
}

#[gpui::test]
async fn remembered_window_bounds_are_saved_on_resize_and_used_on_restart(cx: &mut TestAppContext) {
    use kingfisher_app::remember_window::{WINDOW_PLACEMENT_KEY, WindowPlacement};
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let initial_size = handle
        .update(&mut visual, |_, window, _| {
            window.window_bounds().get_bounds().size
        })
        .expect("window");
    assert_eq!(
        (
            f32::from(initial_size.width),
            f32::from(initial_size.height)
        ),
        (1280.0, 820.0)
    );
    cx.simulate_window_resize(handle.into(), gpui::size(gpui::px(1000.0), gpui::px(700.0)));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let stored = harness
        .choices
        .read(WINDOW_PLACEMENT_KEY)
        .expect("stored placement");
    let placement: WindowPlacement = serde_json::from_str(&stored).expect("placement json");
    assert_eq!((placement.width, placement.height), (1000.0, 700.0));
    let restarted = harness.restarted();
    let (handle2, mut visual2) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual2, &restarted);
    let reopened = handle2
        .update(&mut visual2, |_, window, _| {
            window.window_bounds().get_bounds().size
        })
        .expect("second window");
    assert_eq!(
        (f32::from(reopened.width), f32::from(reopened.height)),
        (1000.0, 700.0)
    );
}

#[gpui::test]
async fn layout_at_960x640_gives_the_board_its_height_and_analysis_its_content_height(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "layout.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    cx.simulate_window_resize(handle.into(), gpui::size(gpui::px(960.0), gpui::px(640.0)));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    pump_ui(&mut visual);
    draw(&mut visual);
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    let panel = visual.debug_bounds("edit-notation-panel").expect("panel");
    let analysis = visual
        .debug_bounds("edit-analysis-slot")
        .expect("analysis slot");
    let empty = visual
        .debug_bounds("analysis-no-engines")
        .expect("empty analysis");
    assert!(f32::from(board.size.width) >= 440.0, "{board:?}");
    assert!((f32::from(board.size.width) - f32::from(board.size.height)).abs() <= 1.0);
    assert!(f32::from(panel.size.width) >= 320.0, "{panel:?}");
    assert!(f32::from(panel.size.height) > f32::from(analysis.size.height));
    assert!(f32::from(empty.size.height) <= 48.0, "{empty:?}");
}

#[gpui::test]
async fn remembered_off_screen_placement_falls_back_to_centered_default_size(
    cx: &mut TestAppContext,
) {
    use kingfisher_app::remember_window::WINDOW_PLACEMENT_KEY;
    let harness = Harness::new();
    harness
        .choices
        .write(
            WINDOW_PLACEMENT_KEY,
            r#"{"x":50000,"y":50000,"width":600,"height":400,"maximized":false}"#,
        )
        .expect("seed placement");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let bounds = handle
        .update(&mut visual, |_, window, _| {
            window.window_bounds().get_bounds()
        })
        .expect("window");
    assert_eq!(
        (f32::from(bounds.size.width), f32::from(bounds.size.height)),
        (1280.0, 820.0)
    );
    assert!(f32::from(bounds.origin.x) < 50000.0);
}

#[gpui::test]
async fn route_guards_cancel_prompts_and_empty_workspace_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "guards.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let start_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("start")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.save_active(false, cx);
        ws.save_active(true, cx);
        ws.reload_from_disk(start_id, super::SaveContinuation::Manual, cx);
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: start_id,
                force_save_as: true,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        );
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: start_id,
                force_save_as: false,
                continuation: super::SaveContinuation::QuitSave,
            },
            cx,
        );
        assert!(ws.tab_issue(start_id).is_none());
        ws.handle_dialog_choice("cancel", cx);
        ws.on_chooser_event(crate::open_game::ChooserEvent::Choose(vec![0]), cx);
        ws.start_active_analysis(start_id, cx);
    });
    open_empty_game(&mut visual, &harness, &handle);
    let game_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("game")
    });
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, |ws, cx| ws.save_active(false, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness
        .prompts
        .push_new_path(Err("save dialog broke".to_owned()));
    workspace_click(&handle, &mut visual, |ws, cx| ws.save_active(false, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("save dialog broke"))
    }));
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(game_id, super::SaveContinuation::Manual, cx);
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: true,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        );
    });
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: true,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Err("again broke".to_owned()));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: true,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("again broke"))
    }));
    // Close both tabs to reach the empty workspace and inactive tab guards.
    workspace_click(&handle, &mut visual, |ws, cx| {
        let ids: Vec<_> = ws.tabs.tabs().iter().map(|tab| tab.id()).collect();
        for id in ids {
            ws.request_close_tab(id, Some(id), cx);
        }
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("No tab open") || tree.contains("Kein Tab"),
        "{tree}"
    );
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.save_active(false, cx);
        ws.reload_from_disk(start_id, super::SaveContinuation::Manual, cx);
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: start_id,
                force_save_as: true,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        );
        ws.nudge_active_tab(-1, cx);
        ws.next_tab(cx);
        ws.previous_tab(cx);
        ws.activate_position(0, cx);
        ws.close_active_tab(cx);
        ws.reorder_tab(start_id, 9, cx);
        ws.refresh_active_view(cx);
        ws.request_close_tab(start_id, None, cx);
        ws.request_close_tab_again(start_id, cx);
        ws.start_active_analysis(start_id, cx);
        ws.activate_tab(start_id, cx);
        ws.continue_quit_saves(cx);
        ws.on_edit_event(
            start_id,
            crate::edit_game::EditGameEvent::ContentChanged,
            cx,
        );
        ws.on_edit_event(
            start_id,
            crate::edit_game::EditGameEvent::PositionChanged,
            cx,
        );
        ws.reload_active_game_view(cx);
        ws.focus_active(cx);
        ws.window_handle = None;
        ws.focus_active(cx);
        ws.show_loaded_game(start_id, cx);
    });
    settle(&mut visual, &harness);
    let dropped = gpui::ExternalPaths(vec![path.clone()].into_iter().collect());
    handle
        .update(&mut visual, |ws, window, cx| {
            ws.handle_drop(&dropped, window, cx)
        })
        .expect("window");
    settle(&mut visual, &harness);
    let title = workspace_click(&handle, &mut visual, move |ws, _| {
        super::navigate_window::tab_display_name(ws, game_id, Language::English)
    });
    assert!(title.is_empty());
    workspace_click(&handle, &mut visual, |ws, cx| ws.reopen_closed_tab(cx));
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn reload_prompt_choice_and_close_flush_failures_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "reload-errors.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    let root = handle.root(cx).expect("root");
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(file_id, super::SaveContinuation::Manual, cx)
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    harness.fs.remove(&path);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(file_id, super::SaveContinuation::Manual, cx)
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    harness.fs.put(&path, PGN_ONE);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.reload_from_disk(file_id, super::SaveContinuation::Manual, cx);
        drop(ws.tabs.close_discard(file_id));
    });
    settle(&mut visual, &harness);
    // Prompt cancel and failure for Save-as continuation.
    let opened = kingfisher_app::open_game::open_file(harness.fs.as_ref(), &path)
        .expect("file")
        .open_game(0)
        .expect("game");
    let file_id2 = workspace_click(&handle, &mut visual, move |ws, cx| {
        let _ = ws.open_loaded_game(opened, cx);
        ws.tabs.active().expect("tab")
    });
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: file_id2,
                force_save_as: true,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Err("path broken".to_owned()));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: file_id2,
                force_save_as: true,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("path broken"))
    }));
    clear_problems(&handle, &mut visual);
    // Unknown save dialog choice aborts safely.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let request = ws.build_in_place_request(file_id2).expect("request");
        let question = super::SaveQuestion {
            tab_id: file_id2,
            request,
            continuation: super::SaveContinuation::Manual,
            error: kingfisher_app::save_game::SaveGameError::ReadOnly(path),
        };
        ws.handle_save_choice(question, "unknown-choice", cx);
    });
    // Dropped job while saving for quit clears quit saves.
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.dialogs.quit_running = true;
        ws.dialogs.quit_queue.push_back(file_id2);
        let request = ws.build_in_place_request(file_id2).expect("request");
        ws.start_manual_save(
            super::SaveTask {
                tab_id: file_id2,
                request,
                continuation: super::SaveContinuation::QuitSave,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.dialogs.quit_running));
    // Quit flush job failure offers the session dialog.
    harness.jobs.drop_next_job();
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    // Quit-save loop skips closed, clean and pending tabs without flushing while saving.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let pending_id = ws
            .tabs
            .open_new(kingfisher_app::arrange_tabs::TabContent::pending(
                kingfisher_app::arrange_tabs::PendingGame {
                    pgn: "1. e4 *".to_owned(),
                    origin: kingfisher_app::edit_game::GameOrigin::New,
                    orientation: Default::default(),
                    selected: Vec::new(),
                    unsaved: true,
                    select_end: false,
                    issue: None,
                },
            ));
        let clean_id = ws.tabs.active().expect("pending");
        ws.saving.begin_saving(file_id2);
        ws.dialogs.quit_running = true;
        ws.dialogs.quit_queue = [file_id, clean_id, pending_id].into_iter().collect();
        ws.continue_quit_saves(cx);
        assert!(!ws.dialogs.quit_running);
        ws.saving.finish_saving(file_id2);
        let _ = ws.tab_issue(pending_id);
        ws.tabs.close_discard(pending_id).ok();
        ws.tabs.close_discard(clean_id).ok();
        let _ = ws.tab_issue(pending_id);
        let start_id = ws
            .tabs
            .tabs()
            .iter()
            .find(|tab| {
                matches!(
                    tab.content(),
                    kingfisher_app::arrange_tabs::TabContent::Start
                )
            })
            .map(|tab| tab.id())
            .expect("start tab");
        ws.activate_tab(start_id, cx);
    });
    settle(&mut visual, &harness);
    // Close-tab save prompt cancel and error; pending issue for a restored tab.
    open_empty_game(&mut visual, &harness, &handle);
    let game_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("game")
    });
    edit_active_tag(&handle, &mut visual);
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Ok(None));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: false,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness
        .prompts
        .push_new_path(Err("close dialog broke".to_owned()));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.begin_save(
            super::save_tab::SaveStart {
                tab_id: game_id,
                force_save_as: false,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        )
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("close dialog broke"))
    }));
    clear_problems(&handle, &mut visual);
    // Pending closes: missing tab skip, dialog blocks further draining.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.dialogs.pending_closes.clear();
        ws.dialogs
            .pending_closes
            .push_back(super::PendingClose::Tab(game_id));
        ws.drain_pending_closes(cx);
        assert!(ws.dialogs.dialog.is_some());
        ws.hide_decision_dialog(cx);
        ws.dialogs
            .pending_closes
            .push_back(super::PendingClose::Tab(game_id));
        ws.dialogs
            .pending_closes
            .push_back(super::PendingClose::Tab(game_id));
        ws.dialogs
            .push_pending_close(super::PendingClose::Tab(game_id));
    });
    // Quit flush with no window handle still completes without removing a window.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.window_handle = None;
        ws.begin_quit(cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 1);
}

#[cfg(unix)]
#[gpui::test]
async fn session_serialization_failure_is_reported_on_tick_and_quit(cx: &mut TestAppContext) {
    use std::os::unix::ffi::OsStringExt;

    let harness = Harness::new();
    let bad = harness
        .dir
        .join(std::ffi::OsString::from_vec(b"bad\0name.pgn".to_vec()));
    harness.fs.put(&bad, PGN_ONE);
    harness.prompts.push_paths(Ok(Some(vec![bad.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(400));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_session(cx));
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("could not be saved"))
    }));
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-quit_anyway");
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn restore_and_session_job_failures_keep_the_window_usable(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.jobs.drop_next_job();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    // Before the failed restore job finishes, scheduling a session is a no-op.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.schedule_session(cx);
        ws.tick_session(cx);
    });
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.dialogs.flush_after_quit = true;
        ws.schedule_session(cx);
        ws.tick_session(cx);
        ws.dialogs.flush_after_quit = false;
    });

    let harness = Harness::new();
    let path = prepare_single(&harness, "session-fail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(400));
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_session(cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn auto_save_skip_missing_and_decision_branches_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autobranches.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.set_auto_save(true, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.set_auto_save(false, cx);
        ws.schedule_auto_save(file_id, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| ws.set_auto_save(true, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);

    // A tab with a manual save in flight is skipped by the auto-save tick.
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let request = ws.build_in_place_request(file_id).expect("request");
        ws.start_manual_save(
            super::SaveTask {
                tab_id: file_id,
                request,
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        );
    });
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    assert_eq!(harness.jobs.pending(), 1);
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);

    // Removing the tab's auto-saver after a successful job takes the missing-saver branch.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.saving.auto_savers.remove(&file_id);
        ws.saving.auto_inflight.remove(&file_id);
        ws.schedule_auto_save(file_id, cx);
    });
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    workspace_click(&handle, &mut visual, move |ws, _| {
        ws.saving.auto_savers.remove(&file_id);
    });
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.saving.any_saving())
    );

    // A dropped auto-save job with the saver already gone also releases saving.
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1100));
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    workspace_click(&handle, &mut visual, move |ws, _| {
        ws.saving.auto_savers.remove(&file_id);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.saving.any_saving())
    );
    clear_problems(&handle, &mut visual);

    // A due auto-save whose tab is no longer a file builds no request.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.tabs
            .replace_content(
                file_id,
                kingfisher_app::arrange_tabs::TabContent::game(
                    kingfisher_app::edit_game::EditedGame::new(),
                ),
            )
            .ok();
        ws.schedule_auto_save(file_id, cx);
    });
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    assert_eq!(harness.jobs.pending(), 0);

    // A due auto-save whose tab is no longer a file reports its decision failure.
    let replacement = kingfisher_app::edit_game::EditedGame::from_opened(
        kingfisher_app::open_game::open_file(harness.fs.as_ref(), &path)
            .expect("file")
            .open_game(0)
            .expect("game"),
    );
    workspace_click(&handle, &mut visual, move |ws, cx| {
        drop(ws.tabs.replace_content(
            file_id,
            kingfisher_app::arrange_tabs::TabContent::game(replacement),
        ));
        ws.sync_tabs(cx);
        ws.schedule_auto_save(file_id, cx);
    });
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick_auto_save(cx));
    workspace_click(&handle, &mut visual, move |ws, _| {
        ws.tabs
            .replace_content(
                file_id,
                kingfisher_app::arrange_tabs::TabContent::game(
                    kingfisher_app::edit_game::EditedGame::new(),
                ),
            )
            .ok();
    });
    harness.fs.put(&path, PGN_TWO);
    let pending = harness.jobs.pending();
    if pending > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| !ws.problems.is_empty())
    );
}

#[gpui::test]
async fn engine_probe_and_persist_job_failures_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/engines/probe")])));
    harness.jobs.drop_next_job();
    press_install(&handle, &mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.persist_engines(cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn open_prompt_open_job_and_recent_write_failures_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    harness
        .prompts
        .push_paths(Err("open dialog broke".to_owned()));
    click_debug(&mut visual, "start-open-file");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("open dialog broke"))
    }));
    clear_problems(&handle, &mut visual);
    let path = prepare_single(&harness, "drop-open-fail.pgn");
    let dropped = gpui::ExternalPaths([path].into_iter().collect());
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    // Opening a chooser row whose load job is dropped reports the failure.
    let multi = harness.path("multi-open-fail.pgn");
    harness.fs.put(&multi, &format!("{PGN_ONE}\n{PGN_TWO}"));
    let dropped = gpui::ExternalPaths([multi].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "chooser-row-0");
    click_debug(&mut visual, "chooser-open");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    // A chooser group path without a file name still renders.
    let weird = harness.dir.join("..");
    harness.fs.put(&weird, &format!("{PGN_ONE}\n{PGN_TWO}"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.open_paths(vec![weird], cx)
    });
    settle(&mut visual, &harness);
    assert!(visual.debug_bounds("game-chooser").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_chooser_event(crate::open_game::ChooserEvent::Cancel, cx)
    });
    settle(&mut visual, &harness);
    // Recent write job failure is reported.
    let recent_path = harness.path("recent-fail.pgn");
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.record_recent(&recent_path, cx)
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn analysis_guards_position_and_event_failures_are_handled(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let start = AnalysisSnapshot {
        position: Chess::new(),
        allowed: true,
        engines: Vec::new(),
    };
    let path = prepare_single(&harness, "analysis-guards.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    let start_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .find(|id| *id != file_id)
            .expect("start")
    });
    let first_snapshot = start.clone();
    let later_snapshot = start.clone();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.start_active_analysis(file_id, cx);
        ws.active.analysis = None;
        ws.start_active_analysis(start_id, cx);
        let action = crate::analyse_position::AnalysisAction::SetEngineEnabled {
            engine: EngineId::new("none"),
            enabled: true,
        };
        assert!(ws.apply_analysis_action(file_id, &action, cx).is_ok());
        ws.refresh_analysis(start_id, cx);
        ws.apply_analysis_visuals(start_id, &first_snapshot, cx);
        ws.active.analysis = None;
        ws.start_active_analysis(file_id, cx);
        assert!(ws.apply_analysis_action(start_id, &action, cx).is_ok());
        ws.apply_analysis_visuals(start_id, &first_snapshot, cx);
        ws.refresh_analysis_at_active(cx);
        ws.on_position_changed(file_id, cx);
        ws.on_analysis_event(
            file_id,
            crate::analyse_position::AnalysisEvent::PlayLine { moves: Vec::new() },
            cx,
        );
    });
    let view = workspace_click(&handle, &mut visual, |ws, _| {
        ws.active.view.clone().expect("view").1
    });
    let snapshot_before = workspace_click(&handle, &mut visual, |ws, _| {
        ws.active
            .slot
            .as_ref()
            .and_then(|slot| slot.borrow().clone())
    });
    assert!(snapshot_before.is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.active.view = Some((start_id, view));
        ws.apply_analysis_visuals(file_id, &later_snapshot, cx);
        ws.active.view = None;
        ws.apply_analysis_visuals(file_id, &later_snapshot, cx);
    });
    // Simpler direct calls for no active analysis and wrong tab.
    let second_snapshot = start.clone();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.active.analysis = None;
        ws.refresh_analysis(file_id, cx);
        ws.refresh_analysis_at_active(cx);
        let action = crate::analyse_position::AnalysisAction::SetEngineEnabled {
            engine: EngineId::new("none"),
            enabled: true,
        };
        assert!(ws.apply_analysis_action(file_id, &action, cx).is_ok());
        ws.apply_analysis_visuals(file_id, &second_snapshot, cx);
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(start_id, cx);
        ws.on_position_changed(file_id, cx);
        ws.on_analysis_event(
            file_id,
            crate::analyse_position::AnalysisEvent::PlayLine { moves: Vec::new() },
            cx,
        );
        ws.on_edit_event(file_id, crate::edit_game::EditGameEvent::ContentChanged, cx);
        ws.activate_tab(file_id, cx);
        ws.refresh_analysis(start_id, cx);
    });
    // A null move makes the position path unavailable and reports an analysis error.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let mut game = kingfisher_app::edit_game::EditedGame::new();
        game.play_step(
            kingfisher_domain::game_tree::Step::Null,
            kingfisher_app::edit_game::PlayChoice::NewMainLine,
        )
        .expect("null");
        game.go_to_path(&[0]);
        ws.tabs
            .replace_content(
                file_id,
                kingfisher_app::arrange_tabs::TabContent::game(game),
            )
            .expect("replace");
        let _ = ws.active.clear();
        ws.refresh_active_view(cx);
        ws.active.analysis = None;
        ws.start_active_analysis(file_id, cx);
        ws.on_position_changed(file_id, cx);
    });
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("not legal"))
    }));
}

#[gpui::test]
async fn activation_and_check_job_failures_are_reported_and_stale_results_are_ignored(
    cx: &mut TestAppContext,
) {
    // Fresh file open: drop the check job after opening the game.
    let harness = Harness::new();
    let path = prepare_single(&harness, "checks.pgn");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let dropped = gpui::ExternalPaths([path].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    harness.jobs.run_one();
    visual.run_until_parked();
    harness.jobs.drop_next_job();
    harness.jobs.run_one();
    visual.run_until_parked();
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    // Stale check result after the tab was closed does not crash.
    clear_problems(&handle, &mut visual);
    let path2 = prepare_single(&harness, "checks-stale.pgn");
    let dropped = gpui::ExternalPaths([path2].into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    harness.jobs.run_one();
    visual.run_until_parked();
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let active = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("active")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.tabs.close_discard(active).ok();
        ws.sync_tabs(cx);
    });
    settle(&mut visual, &harness);

    // Restore active pending tab, then drop its activation job.
    let harness = Harness::new();
    let path3 = prepare_single(&harness, "activation.pgn");
    let (h1, mut v1) = open_file_workspace(cx, &harness, path3).await;
    let bytes = session_bytes(&harness, &h1, &mut v1);
    assert!(!bytes.is_empty());
    let restarted = harness.restarted();
    let (h2, mut v2) = open_workspace(cx, restarted.services()).await;
    restarted.jobs.run_one();
    restarted.jobs.drop_next_job();
    v2.run_until_parked();
    settle(&mut v2, &restarted);
    assert!(h2.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));

    // Restore again and close the pending tab before activation completes.
    let restarted = harness.restarted();
    let (_h3, mut v3) = open_workspace(cx, restarted.services()).await;
    restarted.jobs.run_one();
    v3.run_until_parked();
    let pending_id = workspace_click(&_h3, &mut v3, |ws, _| ws.tabs.active().expect("pending"));
    workspace_click(&_h3, &mut v3, move |ws, cx| {
        ws.refresh_active_view(cx);
        ws.activating.clear();
        ws.refresh_active_view(cx);
        ws.tabs.close_discard(pending_id).ok();
        ws.sync_tabs(cx);
    });
    restarted.jobs.run_one();
    settle(&mut v3, &restarted);
    // Restore and switch to the start tab before the pending activation completes.
    let restarted = harness.restarted();
    let (_h4, mut v4) = open_workspace(cx, restarted.services()).await;
    restarted.jobs.run_one();
    v4.run_until_parked();
    let pending_id = workspace_click(&_h4, &mut v4, |ws, _| ws.tabs.active().expect("pending"));
    let start_id = workspace_click(&_h4, &mut v4, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .find(|id| *id != pending_id)
            .expect("start")
    });
    workspace_click(&_h4, &mut v4, move |ws, cx| ws.activate_tab(start_id, cx));
    restarted.jobs.run_one();
    settle(&mut v4, &restarted);
}

#[gpui::test]
async fn start_page_events_reopen_click_and_placement_failure_are_handled(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-auto-save");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "tab-new");
    settle(&mut visual, &harness);
    let active = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("active")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(active, Some(active), cx)
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "tab-reopen");
    settle(&mut visual, &harness);
    harness.jobs.drop_next_job();
    cx.simulate_window_resize(handle.into(), gpui::size(gpui::px(900.0), gpui::px(600.0)));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[test]
fn open_window_error_display_keeps_its_cause() {
    let error = super::open_window_error(std::io::Error::other("no display"));
    assert!(error.to_string().contains("no display"));
}

#[test]
fn save_errors_have_understandable_dialog_choices() {
    use kingfisher_app::save_game::SaveGameError;
    let language = Language::English;
    let errors = [
        SaveGameError::ChangedElsewhere(PathBuf::from("/a")),
        SaveGameError::ReadOnly(PathBuf::from("/b")),
        SaveGameError::AlreadyExists(PathBuf::from("/c")),
        SaveGameError::EncodingUnsupported(PathBuf::from("/d")),
        SaveGameError::UnrepresentableCharacter {
            path: PathBuf::from("/e"),
            character: 'x',
        },
        SaveGameError::AmbiguousGame {
            path: PathBuf::from("/f"),
            index: 0,
        },
        SaveGameError::GameMissing {
            path: PathBuf::from("/g"),
            index: 0,
        },
        SaveGameError::Io {
            path: PathBuf::from("/h"),
            source: std::io::Error::other("x"),
        },
    ];
    for error in errors {
        let spec = crate::save_game::save_error_spec(language, &error);
        assert!(!spec.title.is_empty() && !spec.message.is_empty());
        assert!(spec.choices.iter().any(|choice| choice.id == "cancel"));
    }
    let quit = crate::save_game::quit_spec(language, 2, true);
    assert!(quit.choices.iter().any(|choice| choice.id == "save_all"));
    let quit_clean = crate::save_game::quit_spec(language, 1, false);
    assert!(
        quit_clean
            .choices
            .iter()
            .any(|choice| choice.id == "discard_all")
    );
    assert_eq!(quit_clean.message, "1 tab has unsaved changes.");
    let quit_two = crate::save_game::quit_spec(language, 2, false);
    assert_eq!(quit_two.message, "2 tabs have unsaved changes.");
    let quit_issue_one = crate::save_game::quit_spec(language, 1, true);
    assert_eq!(
        quit_issue_one.message,
        "1 tab has unsaved changes or file problems."
    );
    let german = crate::save_game::quit_spec(Language::German, 1, false);
    assert_eq!(german.message, "1 Tab hat ungespeicherte Änderungen.");
    let german_two = crate::save_game::quit_spec(Language::German, 2, false);
    assert_eq!(
        german_two.message,
        "2 Tabs haben ungespeicherte Änderungen."
    );
    let changed = crate::save_game::save_error_spec(
        language,
        &SaveGameError::ChangedElsewhere(PathBuf::from("/a")),
    );
    assert_eq!(changed.preferred, Some("save_as"));
    assert!(changed.choices.iter().any(|choice| choice.id == "save_as"));
    assert!(
        changed
            .choices
            .iter()
            .all(|choice| !choice.description.is_empty())
    );
}

#[test]
fn file_issues_restore_and_notices_have_readable_problems() {
    use super::report_problems::*;
    use kingfisher_app::locate_game::TabIssue;
    use kingfisher_app::restore_session::{RestoreNotice, RestoreSessionError, TabReport};
    let language = Language::English;
    let issues = [
        TabIssue::FileChanged {
            path: PathBuf::from("/a"),
        },
        TabIssue::FileMissing {
            path: PathBuf::from("/b"),
        },
        TabIssue::FileUnreadable {
            path: PathBuf::from("/c"),
        },
    ];
    for issue in &issues {
        assert_problem(&issue_problem(language, issue));
        let spec = crate::save_game::close_tab_spec(language, "tab", Some(issue));
        assert!(!spec.message.is_empty());
        let report = TabReport {
            index: 0,
            title: kingfisher_app::arrange_tabs::TabTitle::NewGame,
            issue: issue.clone(),
        };
        assert_problem(&restore_report_problem(language, &report));
    }
    let notices = [
        RestoreNotice::Unreadable {
            backup: PathBuf::from("tabs.json.unreadable-1"),
        },
        RestoreNotice::NewerVersion {
            version: 9,
            backup: PathBuf::from("tabs.json.newer-v9"),
        },
    ];
    for notice in &notices {
        assert_problem(&restore_notice_problem(language, notice));
    }
    let error = RestoreSessionError::Io {
        path: PathBuf::from("tabs.json"),
        source: std::io::Error::other("x"),
    };
    assert_problem(&restore_problem(language, &error));
    assert_problem(&session_write_problem(language, &error));
}

#[test]
fn startup_prompt_analysis_and_storage_problems_are_readable() {
    use super::StartupProblem;
    use super::report_problems::*;
    use kingfisher_app::save_game::SaveGameError;
    let language = Language::English;
    let startup = [
        StartupProblem::ChoiceStoreUnavailable,
        StartupProblem::ChoiceFileMoved(PathBuf::from("b")),
        StartupProblem::ChoiceNewerFormat(2),
        StartupProblem::DataFolderUnavailable(PathBuf::from("/x")),
        StartupProblem::ChosenFolderUnavailable(PathBuf::from("/y")),
    ];
    for problem in startup {
        assert_problem(&choice_problem(language, &problem));
    }
    assert_problem(&prompt_problem(
        language,
        &PromptError::new("dialog failed"),
    ));
    let io_save = SaveGameError::Io {
        path: PathBuf::from("/x"),
        source: std::io::Error::other("x"),
    };
    assert_problem(&save_io_problem(language, &io_save));
    assert_problem(&analyse_problem(language, &AnalyseError::IllegalMove));
    assert_problem(&store_write_problem(language, &StoreError::ReadOnly));
    assert_problem(&store_reset_problem(language, "name"));
    assert_problem(&job_failure_problem(language, super::JobFailure::Panicked));
    assert_problem(&job_failure_problem(language, super::JobFailure::Cancelled));
}

#[gpui::test]
async fn pages_bar_switches_hides_tabs_stops_and_restarts_analysis(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "pages.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    for id in ["sidebar-board", "sidebar-files", "sidebar-engines"] {
        assert!(visual.debug_bounds(id).is_some(), "missing {id}");
    }
    assert!(visual.debug_bounds("tab-bar").is_some());
    let starts = harness.analysis.starts();
    assert_eq!(starts, 1);
    // Leaving Board finishes the typed comment and stops analysis.
    visual.simulate_keystrokes("right d");
    visual.run_until_parked();
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-comment-editor").is_some());
    visual.simulate_input("hello");
    visual.run_until_parked();
    click_debug(&mut visual, "sidebar-files");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    assert!(visual.debug_bounds("tab-bar").is_none());
    assert!(visual.debug_bounds("workspace-toolbar").is_none());
    assert!(visual.debug_bounds("edit-comment-editor").is_none());
    assert_eq!(harness.analysis.drop_count(), 1);
    let root = handle.root(cx).expect("root");
    let comment_saved = root.read_with(cx, |ws, _| {
        let tab = ws.tabs.active_tab().expect("active tab");
        let game = tab.content().as_game().expect("game");
        game.tree().node(game.selected()).is_some_and(|node| {
            node.comments()
                .iter()
                .any(|comment| comment.contains("hello"))
        }) || game.tree().node(game.tree().root()).is_some_and(|node| {
            node.comments()
                .iter()
                .any(|comment| comment.contains("hello"))
        })
    });
    assert!(comment_saved);
    // Switching to Engines keeps Board hidden; returning to Board restarts analysis.
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engines-page").is_some());
    assert!(visual.debug_bounds("files-page").is_none());
    assert_eq!(harness.analysis.starts(), starts);
    click_debug(&mut visual, "sidebar-board");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("game-panel-tabs").is_some());
    assert!(visual.debug_bounds("game-panel-tab-moves").is_some());
    assert_eq!(harness.analysis.starts(), starts + 1);
    // Ctrl/Cmd+Shift+B toggles the left bar; other sidebar keys switch pages.
    visual.simulate_keystrokes("ctrl-shift-b");
    draw(&mut visual);
    assert!(visual.debug_bounds("sidebar").is_none());
    visual.simulate_keystrokes("ctrl-shift-b");
    draw(&mut visual);
    assert!(visual.debug_bounds("sidebar").is_some());
    visual.simulate_keystrokes("ctrl-shift-f");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    visual.simulate_keystrokes("ctrl-shift-e");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engines-page").is_some());
    // The side panel tab can be activated by key and click.
    click_debug(&mut visual, "sidebar-board");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("a");
    draw(&mut visual);
    assert!(visual.debug_bounds("game-panel-tab-moves").is_some());
    click_debug(&mut visual, "game-panel-tab-moves");
}

#[gpui::test]
async fn files_page_creates_renames_removes_chooses_folder_and_opens_files(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("beta.pgn", "beta", FileKind::Game, Vec::new()),
        test_entry("openings", "openings", FileKind::Folder, Vec::new()),
    ]);
    let beta_path = harness.dir.join("games").join("beta.pgn");
    harness.fs.put(&beta_path, PGN_ONE);
    harness
        .fs
        .put(&harness.dir.join("other").join("beta.pgn"), PGN_ONE);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    assert!(visual.debug_bounds("file-row-0").is_some());
    assert!(visual.debug_bounds("file-row-2").is_some());
    // Create a file with the dialog and real clicks.
    click_debug(&mut visual, "files-create-file");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_input("study");
    visual.run_until_parked();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-dialog").is_none());
    assert!(
        harness
            .shelf
            .list()
            .expect("entries")
            .iter()
            .any(|entry| entry.name == "study")
    );
    // Invalid names and failed jobs surface as problems without changing the tree.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::CreateFile {
                parent: EntryPath::root(),
                name: String::new(),
                kind: FileKind::Game,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: String::new(),
                folder: false,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "files-refresh");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-failure").is_some());
    clear_problems(&handle, &mut visual);
    click_debug(&mut visual, "files-retry");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    // Rename alpha (sorted rows place the folder first, then alpha).
    click_debug(&mut visual, "file-row-1");
    click_debug(&mut visual, "files-rename");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("renamed");
    visual.run_until_parked();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let names: Vec<String> = harness
        .shelf
        .list()
        .expect("entries")
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(names.contains(&"renamed".to_owned()), "{names:?}");
    // Remove renamed after confirming the question.
    let sorted = |name: &str| {
        let mut entries = harness.shelf.list().expect("entries");
        entries.sort_by(|left, right| {
            let left_folder = left.kind == FileKind::Folder;
            let right_folder = right.kind == FileKind::Folder;
            right_folder
                .cmp(&left_folder)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
                .then_with(|| left.name.cmp(&right.name))
        });
        entries
            .iter()
            .position(|entry| entry.name == name)
            .expect("sorted entry")
    };
    let target_index = sorted("renamed");
    click_debug(&mut visual, &format!("file-row-{target_index}"));
    click_debug(&mut visual, "files-delete");
    draw(&mut visual);
    assert!(visual.debug_bounds("files-dialog-question").is_some());
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !harness
            .shelf
            .list()
            .expect("entries")
            .iter()
            .any(|entry| entry.name == "renamed")
    );
    // Choose another folder; a rejected folder reports a problem first.
    harness
        .opener
        .set_error(Some(BrowseError::PermissionDenied));
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("other"))));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    harness.opener.set_error(None);
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("other"))));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        harness.opener.roots.lock().expect("roots").last(),
        Some(&harness.dir.join("other"))
    );
    assert_eq!(
        kingfisher_app::browse_files::load_root(harness.choices.as_ref()).0,
        Some(harness.dir.join("other"))
    );
    // A list failure shows the failure notice; retry recovers.
    harness.shelf.set_list_error(Some(BrowseError::NotFound));
    click_debug(&mut visual, "files-refresh");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-failure").is_some());
    harness.shelf.set_list_error(None);
    click_debug(&mut visual, "files-retry");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-failure").is_none());
    // Prompt errors and cancelled dialogs are reported safely.
    clear_problems(&handle, &mut visual);
    harness.prompts.push_folder(Err("no chooser".to_owned()));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    clear_problems(&handle, &mut visual);
    // External changes are listed again when the window becomes active.
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("beta.pgn", "beta", FileKind::Game, Vec::new()),
        test_entry("external.pgn", "external", FileKind::Game, Vec::new()),
    ]);
    handle
        .update(&mut visual, |ws, window, cx| {
            window.activate_window();
            ws.window_activation_changed(window, cx);
        })
        .expect("activation");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let visible_rows = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, cx| ws.browse_view.read(cx).row_count());
    assert_eq!(visible_rows, 3);
    assert!(a11y(&mut visual).contains("external"));
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("beta.pgn", "beta", FileKind::Game, Vec::new()),
    ]);
    click_debug(&mut visual, "files-refresh");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    // Open beta by Enter: it switches to Board and loads a game tab.
    let beta_index = sorted("beta");
    click_debug(&mut visual, &format!("file-row-{beta_index}"));
    visual.run_until_parked();
    draw(&mut visual);
    // Open the selected beta file through its row shortcut route.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::OpenFile {
                path: kingfisher_app::browse_files::EntryPath::from_path(PathBuf::from("beta.pgn"))
                    .expect("path"),
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.page() == super::Page::Board));
}

#[gpui::test]
async fn engines_page_adds_options_removes_reports_missing_and_catalogues(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let engine_path = harness.path("stockfish");
    harness.probe.set_description(
        &engine_path,
        EngineDescription {
            name: "Stockfish".to_owned(),
            author: "Author".to_owned(),
            options: vec![
                EngineOption::Spin {
                    name: "Hash".to_owned(),
                    default: 16,
                    min: 1,
                    max: 128,
                },
                EngineOption::Check {
                    name: "UCI_ShowWDL".to_owned(),
                    default: true,
                },
                EngineOption::Button {
                    name: "Clear Hash".to_owned(),
                },
            ],
        },
    );
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engines-page").is_some());
    assert!(visual.debug_bounds("engines-empty").is_some());
    harness
        .prompts
        .push_paths(Ok(Some(vec![engine_path.clone()])));
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-detail").is_some());
    assert_eq!(harness.probe.button_calls().len(), 0);
    click_debug(&mut visual, "engine-option-spin-inc-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    click_debug(&mut visual, "engine-option-check-uci-showwdl");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    click_debug(&mut visual, "engine-button-clear-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        harness.probe.button_calls(),
        vec![(engine_path.clone(), "Clear Hash".to_owned())]
    );
    // Rename through the name field.
    click_debug(&mut visual, "engine-name-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("Renamed");
    visual.simulate_keystrokes("enter");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let stored = InstalledEngines::load(harness.choices.as_ref()).0;
    assert_eq!(stored.entries()[0].name(), "Renamed");
    assert!(stored.entries()[0].value("Hash").is_some());
    assert!(stored.entries()[0].value("UCI_ShowWDL").is_some());
    // Reset one option and all options.
    click_debug(&mut visual, "engine-option-reset-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        InstalledEngines::load(harness.choices.as_ref()).0.entries()[0]
            .value("Hash")
            .is_none()
    );
    click_debug(&mut visual, "engine-reset");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        InstalledEngines::load(harness.choices.as_ref()).0.entries()[0]
            .values()
            .is_empty()
    );
    let stored_id = InstalledEngines::load(harness.choices.as_ref()).0.entries()[0]
        .id()
        .clone();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::SetOption {
                id: stored_id.clone(),
                value: OptionValue::Spin {
                    name: "Missing".to_owned(),
                    value: 1,
                },
            },
            cx,
        );
    });
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { !ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    // Catalogue requires permission.
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-network-disabled").is_some());
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.catalogue_calls(), 0);
    clear_problems(&handle, &mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let catalogue_entry = EngineEntry {
        name: "Engine Zero".to_owned(),
        version: "1".to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: "https://example.test/e".to_owned(),
        path: "engine".to_owned(),
        elo: Some(3500),
        download_size: Some(10),
        checksum: None,
    };
    harness.downloads.push_catalogue(Ok(vec![catalogue_entry]));
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.downloads.catalogue_calls(), 1);
    assert!(visual.debug_bounds("engine-catalogue-entry-0").is_some());
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-download-result").is_some());
    assert_eq!(harness.downloads.download_calls(), 1);
    // Cancelling a running download reaches the port and shows the result.
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-download-cancel").is_some());
    click_debug(&mut visual, "engine-download-cancel");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let cancelled = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.message.clone())
            .unwrap_or_default()
    });
    assert!(cancelled.contains("cancelled"), "{cancelled}");
    // Catalogue failure and download failure are displayed.
    harness
        .downloads
        .push_catalogue(Err(CatalogueError::InvalidTarget));
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-catalogue-failure").is_some());
    harness
        .downloads
        .push_catalogue(Err(CatalogueError::Request(RequestError::Cancelled)));
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let catalogue_cleared = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().catalogue.failure.is_none()
    });
    assert!(catalogue_cleared);
    harness
        .downloads
        .push_download(Err(CatalogueError::Storage));
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let failed_download = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.failure.as_ref())
            .is_some()
    });
    assert!(failed_download);
    // Remove asks and removes engines until none remain.
    loop {
        let count = handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, cx| ws.install_view.read(cx).state().engines.len());
        if count == 0 {
            break;
        }
        draw(&mut visual);
        click_debug(&mut visual, "engine-remove");
        draw(&mut visual);
        assert!(visual.debug_bounds("engine-remove-question").is_some());
        click_debug(&mut visual, "engine-remove-confirm");
        pump_ui(&mut visual);
        settle(&mut visual, &harness);
    }
    assert!(
        InstalledEngines::load(harness.choices.as_ref())
            .0
            .is_empty()
    );
    // A missing engine path is reported when the page opens.
    let missing = PathBuf::from("/missing/engine");
    let harness2 = Harness::new();
    seed_installed_engines(
        &harness2,
        &[(missing.to_string_lossy().as_ref(), "Missing")],
    );
    let (handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    click_debug(&mut visual2, "sidebar-engines");
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("engine-missing").is_some());
    let _ = handle2;
}

#[test]
fn installed_engine_errors_map_to_translated_problems() {
    use kingfisher_app::install_engine::InstalledEngineError;
    use kingfisher_app::run_engine::OptionRejection;
    let errors = [
        InstalledEngineError::EmptyPath,
        InstalledEngineError::MissingName,
        InstalledEngineError::DuplicatePath,
        InstalledEngineError::UnknownEngine,
        InstalledEngineError::UnknownOption {
            name: "Hash".to_owned(),
        },
        InstalledEngineError::InvalidOptionValue {
            name: "Hash".to_owned(),
            reason: OptionRejection::OutOfRange,
        },
    ];
    let mut messages = std::collections::BTreeSet::new();
    for error in &errors {
        let problem = super::install_engine::installed_error_problem(Language::English, error);
        assert!(!problem.message.is_empty());
        assert!(!problem.action.is_empty());
        messages.insert(problem.message);
    }
    assert_eq!(messages.len(), errors.len());
}

#[test]
fn engine_settings_take_lines_from_multipv_and_keep_other_options() {
    let values = vec![
        OptionValue::Spin {
            name: "MultiPV".to_owned(),
            value: 4,
        },
        OptionValue::Spin {
            name: "Hash".to_owned(),
            value: 128,
        },
        OptionValue::Check {
            name: "UCI_ShowWDL".to_owned(),
            value: true,
        },
    ];
    let settings = super::analyse_engines::settings_of(&values);
    assert_eq!(settings.lines.get(), 4);
    assert_eq!(settings.options.len(), 2);
    assert!(
        settings
            .options
            .iter()
            .all(|value| value.name() != "MultiPV")
    );
    let zero = super::analyse_engines::settings_of(&[OptionValue::Spin {
        name: "MultiPV".to_owned(),
        value: 0,
    }]);
    assert_eq!(zero.lines.get(), 1);
    let huge = super::analyse_engines::settings_of(&[OptionValue::Spin {
        name: "MultiPV".to_owned(),
        value: 100_000,
    }]);
    assert_eq!(huge.lines.get(), 1);
}

struct OnlyPrompts;

impl PromptPaths for OnlyPrompts {
    fn prompt_for_paths(
        &self,
        _cx: &App,
        _title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<Vec<PathBuf>>, PromptError>> {
        Box::pin(async { Ok(None) })
    }

    fn prompt_for_new_path(
        &self,
        _cx: &App,
        _prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        Box::pin(async { Ok(None) })
    }
}

struct OnlyProbe;

impl ProbeEngine for OnlyProbe {
    fn probe(&self, binary: &EngineBinary, _cancel: Cancel) -> Result<String, EngineError> {
        if binary.path == Path::new("/bad") {
            Err(EngineError::NotAnEngine)
        } else {
            Ok("Probe Name".to_owned())
        }
    }
}

#[gpui::test]
async fn default_prompt_folder_and_probe_describe_press_are_safe(_cx: &mut TestAppContext) {
    let cx = _cx;
    let prompts = OnlyPrompts;
    let future = cx.update(|cx| prompts.prompt_for_folder(cx, "Choose", Path::new("/tmp")));
    assert_eq!(future.await.expect("folder"), None);
    let probe = OnlyProbe;
    let description = probe
        .describe(&EngineBinary::new("/good"), Cancel::new())
        .expect("description");
    assert_eq!(description.name, "Probe Name");
    assert!(description.options.is_empty());
    assert!(matches!(
        probe.describe(&EngineBinary::new("/bad"), Cancel::new()),
        Err(EngineError::NotAnEngine)
    ));
    probe
        .press_option(&EngineBinary::new("/good"), "Clear", Cancel::new())
        .expect("press");
}

fn key_event(key: &str, shift: bool) -> gpui::KeyDownEvent {
    gpui::KeyDownEvent {
        keystroke: gpui::Keystroke {
            modifiers: Modifiers {
                shift,
                ..Modifiers::none()
            },
            key: key.to_owned(),
            key_char: None,
        },
        is_held: false,
        prefer_character_input: false,
    }
}

#[gpui::test]
async fn sidebar_entries_hide_shortcut_text_and_show_it_in_tooltip_and_description(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let board = visual
        .debug_bounds("sidebar-board")
        .expect("board sidebar item");
    assert!(
        f32::from(board.size.height) < 56.0,
        "sidebar entry should shrink without the hint line: {board:?}"
    );
    let tree: serde_json::Value =
        serde_json::from_str(&a11y(&mut visual)).expect("accessibility tree");
    let board_node = tree
        .get("nodes")
        .and_then(serde_json::Value::as_object)
        .and_then(|nodes| {
            nodes.values().find(|node| {
                node.get("aria")
                    .and_then(|aria| aria.get("label"))
                    .and_then(serde_json::Value::as_str)
                    == Some("Board")
            })
        })
        .and_then(|node| node.get("aria"))
        .expect("board accessible node");
    assert_eq!(
        board_node
            .get("description")
            .and_then(serde_json::Value::as_str),
        Some("Ctrl+Shift+G")
    );
    visual.simulate_mouse_move(board.center(), None, Modifiers::none());
    visual.executor().advance_clock(Duration::from_millis(600));
    visual.run_until_parked();
    draw(&mut visual);
    assert!(
        visual.debug_bounds("text-tooltip").is_some(),
        "sidebar entry shows shortcut in its tooltip"
    );
    let hovered = a11y(&mut visual);
    assert!(hovered.contains("Ctrl+Shift+G"), "{hovered}");
    // German titles fit without clipping inside the sidebar entries.
    cx.update(|cx| Language::German.apply(cx));
    draw(&mut visual);
    for (id, title) in [
        ("sidebar-board", "Brett"),
        ("sidebar-files", "Dateien"),
        ("sidebar-engines", "Engines"),
    ] {
        let item = visual.debug_bounds(id).expect("sidebar item");
        let title_id: &'static str = Box::leak(
            format!("sidebar-title-{}", id.trim_start_matches("sidebar-")).into_boxed_str(),
        );
        let title_bounds = visual.debug_bounds(title_id).expect("sidebar title");
        assert!(title_bounds.size.width <= item.size.width, "{title}");
        assert!(
            title_bounds.origin.x >= item.origin.x
                && title_bounds.origin.x + title_bounds.size.width
                    <= item.origin.x + item.size.width
        );
    }
    let _ = handle;
}

#[gpui::test]
async fn sidebar_accessor_keyboard_and_same_page_switching_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.sidebar_visible()));
    // Clicking the active Board item keeps the page and focuses it again.
    click_debug(&mut visual, "sidebar-board");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    // Keyboard activation switches pages and ignores modified or other keys.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.sidebar_key(
            super::show_page::Section::Page(super::Page::Board),
            &key_event("enter", false),
            cx,
        );
        ws.sidebar_key(
            super::show_page::Section::Page(super::Page::Files),
            &key_event("space", false),
            cx,
        );
        ws.sidebar_key(
            super::show_page::Section::Page(super::Page::Engines),
            &key_event("enter", true),
            cx,
        );
        ws.sidebar_key(
            super::show_page::Section::Page(super::Page::Board),
            &key_event("x", false),
            cx,
        );
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("files-page").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.sidebar_key(
            super::show_page::Section::Page(super::Page::Board),
            &key_event("space", false),
            cx,
        );
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
}

#[gpui::test]
async fn files_page_covers_folder_creation_cancel_and_job_failures(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.shelf.set_entries(vec![
        test_entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        test_entry("openings", "openings", FileKind::Folder, Vec::new()),
    ]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    // Create a folder through the dialog.
    click_debug(&mut visual, "files-create-dir");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_input("archive");
    visual.run_until_parked();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(
        harness
            .shelf
            .list()
            .expect("entries")
            .iter()
            .any(|entry| entry.name == "archive")
    );
    // Cancelled folder prompt leaves the root unchanged.
    let roots_before = harness.opener.roots.lock().expect("roots").len();
    harness.prompts.push_folder(Ok(None));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        harness.opener.roots.lock().expect("roots").len(),
        roots_before
    );
    // A dropped opener job reports a problem.
    clear_problems(&handle, &mut visual);
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("other"))));
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    // A dropped create job reports a problem and keeps the dialog open.
    draw(&mut visual);
    click_debug(&mut visual, "files-create-file");
    draw(&mut visual);
    click_debug(&mut visual, "files-dialog-field");
    visual.simulate_input("dropped");
    visual.run_until_parked();
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "files-dialog-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    // A dropped rename job reports a problem.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

fn test_catalogue_entry(name: &str, version: &str) -> EngineEntry {
    EngineEntry {
        name: name.to_owned(),
        version: version.to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: "https://example.test/engine".to_owned(),
        path: "engine".to_owned(),
        elo: Some(3500),
        download_size: Some(10),
        checksum: None,
    }
}

#[gpui::test]
async fn engines_page_covers_job_failures_guards_and_empty_versions(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let engine_path = harness.path("stockfish");
    harness.probe.set_description(
        &engine_path,
        EngineDescription {
            name: "Stockfish".to_owned(),
            author: "Author".to_owned(),
            options: vec![EngineOption::Button {
                name: "Clear Hash".to_owned(),
            }],
        },
    );
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    // Refresh, unknown engine events, missing catalogue entries and no cancellation.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Refresh, cx);
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::Remove(EngineId::new("ghost")),
            cx,
        );
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::PressButton {
                id: EngineId::new("ghost"),
                name: "Clear".to_owned(),
            },
            cx,
        );
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    // Add a button option engine, then report probe errors and dropped jobs.
    harness
        .prompts
        .push_paths(Ok(Some(vec![engine_path.clone()])));
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness
        .probe
        .set_button_error(Some(EngineError::NotAnEngine));
    click_debug(&mut visual, "engine-button-clear-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.probe.set_button_error(None);
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "engine-button-clear-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    // With network disabled both catalogue load and download report the denial.
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.len() >= 2)
    );
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    // A dropped catalogue job reports a catalogue failure.
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().catalogue.failure.is_some()
    }));
    clear_problems(&handle, &mut visual);
    // A second load while loading is ignored, and an empty version keeps the name.
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Empty Version", "")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.catalogue_calls(), 1);
    draw(&mut visual);
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .is_some_and(|download| download.failure.is_some())
    }));
    // A successful download of an entry without version uses its bare name.
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let titled = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, cx| {
            ws.install_view
                .read(cx)
                .state()
                .download
                .as_ref()
                .map(|download| download.name.clone())
        })
        .unwrap_or_default();
    assert_eq!(titled, "Empty Version");
}

#[gpui::test]
async fn engines_page_installs_downloads_guards_restarts_and_cancels_on_permission_off(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Poller", "1")]));
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    // A queued download is active and a second download request is ignored.
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.download_calls(), 1);
    draw(&mut visual);
    let installed = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, cx| ws.install_view.read(cx).state().engines.len());
    assert_eq!(installed, 1);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.message.clone())
            .is_some()
    }));
    // Cancelling and restarting the catalogue makes the older result stale.
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("First", "1")]));
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Second", "2")]));
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let entries = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().catalogue.entries.clone()
    });
    assert_eq!(entries[0].name, "Second");
    // Turning network off cancels a queued download and shows it as cancelled.
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let message = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.message.clone())
    });
    assert!(
        message
            .as_deref()
            .is_some_and(|text| text.contains("cancelled")),
        "{message:?}"
    );
    assert!(harness.downloads.last_cancel_cancelled());
}

#[gpui::test]
async fn folder_rename_updates_open_tab_recent_and_in_flight_auto_save(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let beta = games.join("books").join("beta.pgn");
    harness.fs.put(&beta, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "books",
        "books",
        FileKind::Folder,
        vec![test_entry(
            "books/beta.pgn",
            "beta",
            FileKind::Game,
            Vec::new(),
        )],
    )]);
    let launch = Launch {
        paths: vec![beta.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    // Start a folder rename, then queue an auto-save request that still captures
    // the old path while the rename job runs first.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("books")).expect("path"),
                name: "library".to_owned(),
                folder: true,
            },
            cx,
        );
    });
    harness.clock.advance(Duration::from_millis(1200));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    assert!(harness.jobs.pending() >= 2);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let root = handle.root(cx).expect("root");
    let renamed = root.read_with(cx, |ws, _| {
        let tab = ws
            .tabs
            .tabs()
            .iter()
            .find(|tab| tab.content().as_game().is_some())
            .expect("game tab");
        tab.title()
    });
    assert_eq!(
        renamed,
        kingfisher_app::arrange_tabs::TabTitle::File {
            path: games.join("library/beta.pgn"),
            index: 0
        }
    );
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .filter_map(|tab| tab.content().as_game())
            .any(|game| game.is_unsaved())
    }));
    let old_path = games.join("books/beta.pgn");
    let new_path = games.join("library/beta.pgn");
    let bytes = harness.fs.bytes(&old_path).expect("old file");
    harness.fs.remove(&old_path);
    harness.fs.put_bytes(&new_path, &bytes);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    let (still_connected, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let connected = matches!(
            game.origin(),
            kingfisher_app::edit_game::GameOrigin::File(place)
                if place.path == games.join("library/beta.pgn")
        );
        (connected, game.is_unsaved())
    });
    assert!(still_connected);
    assert!(!unsaved);
    let recent = root.read_with(cx, |ws, _| {
        ws.recent
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(recent, vec![games.join("library/beta.pgn")]);
    assert_eq!(
        kingfisher_app::browse_files::load_root(harness.choices.as_ref()).0,
        None
    );
    let stored = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .unwrap_or_default();
    assert!(stored.contains("library"), "{stored}");
}

#[gpui::test]
async fn removing_a_file_marks_the_tab_immediately_and_drops_late_auto_save(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let launch = Launch {
        paths: vec![alpha.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Remove {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
            },
            cx,
        );
    });
    harness.clock.advance(Duration::from_millis(1200));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    assert!(harness.jobs.pending() >= 2);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let root = handle.root(cx).expect("root");
    let (issue, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        (game.file_issue().is_some(), game.is_unsaved())
    });
    assert!(issue);
    assert!(unsaved);
    harness.fs.remove(&alpha);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    let (issue, unsaved, recent_unavailable) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let recent_unavailable = ws
            .recent
            .entries
            .iter()
            .find(|entry| entry.path == alpha)
            .is_some_and(|entry| !entry.available);
        (
            game.file_issue().is_some(),
            game.is_unsaved(),
            recent_unavailable,
        )
    });
    assert!(issue);
    assert!(unsaved);
    assert!(recent_unavailable);
}

#[gpui::test]
async fn sidebar_visibility_is_remembered_across_a_restart(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-shift-b");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("sidebar").is_none());
    let _ = handle;
    let restarted = harness.restarted();
    let (handle2, mut visual2) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    let root = handle2.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.sidebar_visible()));
    assert!(visual2.debug_bounds("sidebar").is_none());
}

#[gpui::test]
async fn rename_waits_for_an_in_flight_save_and_then_follows_the_new_path(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let launch = Launch {
        paths: vec![alpha.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1200));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    let pending = harness.jobs.pending();
    assert!(pending >= 1);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    let root = handle.root(cx).expect("root");
    assert_eq!(harness.jobs.pending(), pending);
    assert!(root.read_with(cx, |ws, _| ws.files.next_change().is_some()));
    settle(&mut visual, &harness);
    let (path, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let path = match game.origin() {
            kingfisher_app::edit_game::GameOrigin::File(place) => Some(place.path.clone()),
            _ => None,
        };
        (path, game.is_unsaved())
    });
    assert_eq!(path, Some(games.join("renamed.pgn")));
    assert!(!unsaved);
}

#[gpui::test]
async fn failed_probe_discards_installed_files_and_reports_cleanup_failures(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness.probe.set(
        Path::new("/downloaded/engine"),
        Err(EngineError::NotAnEngine),
    );
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Broken", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.downloads.discard_calls(), 1);
    let failure = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .is_some_and(|download| download.failure.is_some())
    });
    assert!(failure);
    clear_problems(&handle, &mut visual);
    harness.downloads.fail_discard(CatalogueError::Storage);
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 2);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.downloads.allow_discard();
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/dropped/engine"),
        4,
    )));
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    harness.jobs.drop_next_job();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 3);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn folder_choice_save_failures_are_reported_and_retried(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::new());
    let other = harness.dir.join("other");
    let (handle, mut visual) =
        open_workspace(cx, harness.services_with(store.clone(), Launch::default())).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    harness.prompts.push_folder(Ok(Some(other.clone())));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert_eq!(
        root.read_with(cx, |ws, _| ws.files.root().to_path_buf()),
        other
    );
    store.allow();
    harness.prompts.push_folder(Ok(Some(other.clone())));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        kingfisher_app::browse_files::load_root(store.as_ref()).0,
        Some(other)
    );
}

#[gpui::test]
async fn late_cancelled_download_result_is_discarded(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Late", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.downloads.ignore_cancel();
    harness
        .downloads
        .push_download(Ok(DownloadedEngine::new(PathBuf::from("/late/engine"), 3)));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 1);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.is_empty()));
}

#[gpui::test]
async fn ordered_setting_saves_keep_the_newest_waiting_value(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_auto_save_in_order(
            kingfisher_app::save_game::AutoSaveSetting { enabled: false },
            cx,
        );
        ws.save_auto_save_in_order(
            kingfisher_app::save_game::AutoSaveSetting { enabled: true },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("true")
    );
    let first = kingfisher_app::remember_window::WindowPlacement {
        x: 10.0,
        y: 20.0,
        width: 800.0,
        height: 600.0,
        maximized: false,
    };
    let second = kingfisher_app::remember_window::WindowPlacement {
        x: 30.0,
        y: 40.0,
        width: 1000.0,
        height: 700.0,
        maximized: true,
    };
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_placement_in_order(first, cx);
        ws.save_placement_in_order(second, cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        kingfisher_app::remember_window::load(harness.choices.as_ref()).0,
        Some(second)
    );
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.toggle_sidebar(cx);
        ws.toggle_sidebar(cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::remember_window::SIDEBAR_VISIBLE_KEY)
            .as_deref(),
        Some("true")
    );
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.install_flow
            .engines_mut()
            .add(EngineBinary::new("/engines/a"), "A")
            .expect("first engine");
        ws.persist_engines(cx);
        ws.install_flow
            .engines_mut()
            .add(EngineBinary::new("/engines/b"), "B")
            .expect("second engine");
        ws.persist_engines(cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(
        InstalledEngines::load(harness.choices.as_ref())
            .0
            .entries()
            .len(),
        2
    );
}

#[gpui::test]
async fn cancelling_during_probe_and_dropped_download_jobs_end_visibly(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Probe", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/probing/engine"),
        5,
    )));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 1);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().engines.is_empty()
    }));
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(!root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert!(root.read_with(cx, |ws, _| ws.install_flow.download().is_none()));
    clear_problems(&handle, &mut visual);
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/probing/panic"),
        5,
    )));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    harness.probe.panic_next_describe();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert_eq!(harness.downloads.discard_calls(), 2);
}

#[gpui::test]
async fn dropped_discard_job_reports_a_problem(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Discard", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/discard/engine"),
        5,
    )));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn files_refresh_and_folder_choices_drop_stale_results(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let other = harness.dir.join("other");
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("first"))));
    harness.prompts.push_folder(Ok(Some(other.clone())));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    draw(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::Refresh, cx);
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::Refresh, cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("file-row-0").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::ChooseFolder, cx);
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::ChooseFolder, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert_eq!(
        root.read_with(cx, |ws, _| ws.files.root().to_path_buf()),
        other
    );
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("stale"))));
    harness
        .prompts
        .push_folder(Ok(Some(harness.dir.join("final"))));
    click_debug(&mut visual, "files-change-dir");
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(crate::browse_files::BrowseFilesEvent::ChooseFolder, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        root.read_with(cx, |ws, _| ws.files.root().to_path_buf()),
        harness.dir.join("final")
    );
}

#[gpui::test]
async fn dropped_file_operations_and_recent_writes_report_problems(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Remove {
                path: EntryPath::from_path(PathBuf::from("missing.pgn")).expect("path"),
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("missing.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Remove {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
            },
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.persist_recent_snapshot(cx);
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn recent_save_store_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::new());
    let (handle, mut visual) =
        open_workspace(cx, harness.services_with(store, Launch::default())).await;
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.persist_recent_snapshot(cx);
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn root_save_job_failure_reports_and_retries_the_waiting_root(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.files.request_root_save().expect("first root write");
        let job = ws.files.begin_folder();
        ws.files
            .finish_folder::<()>(job, Ok(Ok((PathBuf::from("/newroot"), ws.files.shelf()))))
            .expect("current")
            .expect("opened")
            .expect("root");
        assert!(ws.files.request_root_save().is_none());
        ws.files_folder_opened(cx);
        ws.finish_root_write(Err(super::JobFailure::Cancelled), cx);
    });
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert_eq!(
        kingfisher_app::browse_files::load_root(harness.choices.as_ref()).0,
        Some(PathBuf::from("/newroot"))
    );
}

#[gpui::test]
async fn manual_save_during_a_file_rename_waits_and_writes_the_new_path(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let launch = Launch {
        paths: vec![alpha.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
    });
    assert_eq!(harness.jobs.pending(), 1);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_active(false, cx);
    });
    assert_eq!(harness.jobs.pending(), 1);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.saving.any_saving()));
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let renamed = games.join("renamed.pgn");
    let original = harness.fs.bytes(&alpha).expect("original bytes");
    harness.fs.remove(&alpha);
    harness.fs.put_bytes(&renamed, &original);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert_ne!(
        harness.fs.bytes(&renamed).expect("saved"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&alpha).is_none());
    let (path, unsaved) = root.read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let path = match game.origin() {
            kingfisher_app::edit_game::GameOrigin::File(place) => Some(place.path.clone()),
            _ => None,
        };
        (path, game.is_unsaved())
    });
    assert_eq!(path, Some(renamed));
    assert!(!unsaved);
}

#[gpui::test]
async fn failed_rename_releases_a_waiting_save_on_the_old_path(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
    let launch = Launch {
        paths: vec![alpha.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
        ws.save_active(false, cx);
    });
    assert_eq!(harness.jobs.pending(), 1);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| !ws.problems.is_empty())
    );
    assert_ne!(
        harness.fs.bytes(&alpha).expect("saved old path"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&games.join("renamed.pgn")).is_none());
    let (path, unsaved) = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        let game = ws
            .tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .expect("game");
        let path = match game.origin() {
            kingfisher_app::edit_game::GameOrigin::File(place) => Some(place.path.clone()),
            _ => None,
        };
        (path, game.is_unsaved())
    });
    assert_eq!(path, Some(alpha));
    assert!(!unsaved);
}

#[gpui::test]
async fn quitting_between_rename_and_save_waits_and_uses_the_new_path(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let launch = Launch {
        paths: vec![alpha.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
        ws.begin_quit(cx);
    });
    assert_eq!(harness.jobs.pending(), 1);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let renamed = games.join("renamed.pgn");
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .find_map(|tab| tab.content().as_game())
            .is_some_and(|game| {
                matches!(
                    game.origin(),
                    kingfisher_app::edit_game::GameOrigin::File(place)
                        if place.path == games.join("renamed.pgn")
                )
            })
    }));
    let original = harness.fs.bytes(&alpha).expect("original bytes");
    harness.fs.remove(&alpha);
    harness.fs.put_bytes(&renamed, &original);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.handle_dialog_choice("save_all", cx);
    });
    assert!(harness.jobs.pending() >= 1);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        visual.run_until_parked();
    }
    settle(&mut visual, &harness);
    assert_ne!(
        harness.fs.bytes(&renamed).expect("saved new path"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&alpha).is_none());
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn closing_waits_for_the_ordered_recent_snapshot(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let path = harness.path("closing-recent.pgn");
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.recent.remember(&path);
        ws.persist_recent_snapshot(cx);
        ws.begin_quit(cx);
    });
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() >= 1);
    assert!(
        harness
            .choices
            .read(kingfisher_app::open_game::RECENT_KEY)
            .is_none()
    );
    assert_eq!(cx.windows().len(), 1);
    settle(&mut visual, &harness);
    let stored = harness
        .choices
        .read(kingfisher_app::open_game::RECENT_KEY)
        .expect("recent written");
    assert!(stored.contains("closing-recent.pgn"), "{stored}");
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn failed_setting_is_reported_and_retried_once_on_close(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::allowing());
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(
            Arc::clone(&store) as Arc<dyn ChoiceStore>,
            Launch::default(),
        ),
    )
    .await;
    settle(&mut visual, &harness);
    store.fail();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.save_auto_save_in_order(
            kingfisher_app::save_game::AutoSaveSetting { enabled: false },
            cx,
        );
    });
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    store.allow();
    workspace_click(&handle, &mut visual, |ws, cx| ws.begin_quit(cx));
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() >= 1);
    settle(&mut visual, &harness);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(&mut visual);
    }
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(
        store
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("false")
    );
}

#[gpui::test]
async fn removing_a_managed_engine_waits_for_its_processes_and_trashes_its_folder(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    harness.analysis.hold_shutdown();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Managed", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    let folder = harness.dir.join("engines/Managed-1");
    let binary = folder.join("engine");
    harness
        .downloads
        .push_download(Ok(DownloadedEngine::with_cleanup(
            binary,
            5,
            folder.clone(),
            true,
        )));
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove");
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("trash"), "{}", a11y(&mut visual));
    click_debug(&mut visual, "engine-remove-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(harness.downloads.trash_calls().is_empty());
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    harness.analysis.release_shutdowns();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.trash_calls(), vec![folder.clone()]);

    let user_engine = harness.path("chosen-engine");
    harness.fs.put(&user_engine, "binary");
    harness.probe.set(&user_engine, Ok("Chosen"));
    harness
        .prompts
        .push_paths(Ok(Some(vec![user_engine.clone()])));
    draw(&mut visual);
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove");
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("stays"), "{}", a11y(&mut visual));
    click_debug(&mut visual, "engine-remove-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    assert_eq!(harness.downloads.trash_calls(), vec![folder]);
    assert!(harness.fs.bytes(&user_engine).is_some());
    assert!(visual.debug_bounds("engines-page").is_some());

    let second_folder = harness.dir.join("engines/Managed-1-2");
    let second_binary = second_folder.join("engine");
    harness
        .downloads
        .push_download(Ok(DownloadedEngine::with_cleanup(
            second_binary,
            5,
            second_folder,
            true,
        )));
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness.downloads.fail_trash(CatalogueError::Trash);
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove");
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("trash"))
    }));
    assert_eq!(harness.downloads.trash_calls().len(), 2);
}

#[gpui::test]
async fn closing_a_tab_waits_behind_a_rename_when_a_manual_save_is_also_queued(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let games = harness.dir.join("games");
    let alpha = games.join("alpha.pgn");
    harness.fs.put(&alpha, PGN_GAME);
    harness.shelf.set_entries(vec![test_entry(
        "alpha.pgn",
        "alpha",
        FileKind::Game,
        Vec::new(),
    )]);
    let launch = Launch {
        paths: vec![alpha.clone()],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("file tab"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.on_browse_files_event(
            crate::browse_files::BrowseFilesEvent::Rename {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "renamed".to_owned(),
                folder: false,
            },
            cx,
        );
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.handle_dialog_choice("save", cx);
    });
    workspace_click(&handle, &mut visual, |ws, cx| ws.save_active(false, cx));
    assert!(root.read_with(cx, |ws, _| {
        ws.saving
            .waiting_saves
            .iter()
            .any(|save| save.continuation == super::SaveContinuation::CloseTab)
    }));
    harness.jobs.run_one();
    pump_ui(&mut visual);
    let renamed = games.join("renamed.pgn");
    let original = harness.fs.bytes(&alpha).expect("original bytes");
    harness.fs.remove(&alpha);
    harness.fs.put_bytes(&renamed, &original);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        visual.run_until_parked();
    }
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert_ne!(
        harness.fs.bytes(&renamed).expect("saved new path"),
        PGN_GAME.as_bytes()
    );
    assert!(harness.fs.bytes(&alpha).is_none());
}
