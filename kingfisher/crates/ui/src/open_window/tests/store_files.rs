//! Game files and sessions in memory for the window tests.

use super::*;

#[derive(Clone)]
pub(super) struct Stored {
    pub(super) bytes: Vec<u8>,
    pub(super) stamp: FileStamp,
}

pub(super) fn stamp_for(bytes: &[u8], nanos: Option<u64>) -> FileStamp {
    let mut sha = [0u8; 32];
    for (index, byte) in bytes.iter().enumerate() {
        let slot = index % 32;
        sha[slot] = sha[slot].wrapping_mul(31).wrapping_add(*byte);
    }
    sha[31] = sha[31].wrapping_add(bytes.len() as u8);
    FileStamp::new(bytes.len() as u64, nanos, sha)
}

pub(super) struct MemState {
    pub(super) files: BTreeMap<PathBuf, Stored>,
    pub(super) dirs: HashSet<PathBuf>,
    pub(super) read_only: HashSet<PathBuf>,
    pub(super) session: Option<Vec<u8>>,
    pub(super) backups: Vec<(PathBuf, Vec<u8>)>,
    pub(super) clock: u64,
    pub(super) fail_session_read: bool,
    pub(super) fail_session_write: bool,
    pub(super) fail_backup: bool,
    pub(super) fail_meta: bool,
    pub(super) fail_save_write: bool,
}

pub(super) struct MemoryFs {
    pub(super) state: Mutex<MemState>,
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
    pub(super) fn put(&self, path: &Path, text: &str) -> FileStamp {
        self.put_bytes(path, text.as_bytes())
    }

    pub(super) fn put_bytes(&self, path: &Path, bytes: &[u8]) -> FileStamp {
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

    pub(super) fn bytes(&self, path: &Path) -> Option<Vec<u8>> {
        lock(&self.state)
            .files
            .get(path)
            .map(|file| file.bytes.clone())
    }

    pub(super) fn text(&self, path: &Path) -> Option<String> {
        self.bytes(path)
            .and_then(|bytes| String::from_utf8(bytes).ok())
    }

    pub(super) fn remove(&self, path: &Path) {
        lock(&self.state).files.remove(path);
    }

    pub(super) fn add_dir(&self, path: &Path) {
        lock(&self.state).dirs.insert(path.to_path_buf());
    }

    pub(super) fn set_read_only(&self, path: &Path) {
        lock(&self.state).read_only.insert(path.to_path_buf());
    }

    pub(super) fn set_session(&self, bytes: &[u8]) {
        lock(&self.state).session = Some(bytes.to_vec());
    }

    pub(super) fn session(&self) -> Option<Vec<u8>> {
        lock(&self.state).session.clone()
    }

    pub(super) fn backups(&self) -> Vec<(PathBuf, Vec<u8>)> {
        lock(&self.state).backups.clone()
    }

    pub(super) fn fail_session_read(&self, value: bool) {
        lock(&self.state).fail_session_read = value;
    }

    pub(super) fn fail_session_write(&self, value: bool) {
        lock(&self.state).fail_session_write = value;
    }

    pub(super) fn fail_backup(&self, value: bool) {
        lock(&self.state).fail_backup = value;
    }

    pub(super) fn fail_meta(&self, value: bool) {
        lock(&self.state).fail_meta = value;
    }

    pub(super) fn fail_save_write(&self, value: bool) {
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

pub(super) fn session_io(path: &Path, message: &str) -> RestoreSessionError {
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

pub(super) fn backup_name(state: &mut MemState, suffix: &str) -> PathBuf {
    let bytes = state.session.take().unwrap_or_default();
    let path = PathBuf::from(format!("tabs.json.{suffix}"));
    state.backups.push((path.clone(), bytes));
    path
}
