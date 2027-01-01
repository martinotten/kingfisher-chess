//! Folders in memory for the window tests.

use super::*;

#[derive(Default)]
pub(super) struct FakeShelf {
    pub(super) entries: Mutex<Vec<FileEntry>>,
    pub(super) list_error: Mutex<Option<BrowseError>>,
}

impl FakeShelf {
    pub(super) fn set_entries(&self, entries: Vec<FileEntry>) {
        *lock(&self.entries) = entries;
    }

    pub(super) fn set_list_error(&self, error: Option<BrowseError>) {
        *lock(&self.list_error) = error;
    }
}

pub(super) fn find_entry_mut<'a>(
    entries: &'a mut [FileEntry],
    path: &EntryPath,
) -> Option<&'a mut FileEntry> {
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

pub(super) fn remove_entry_at(entries: &mut Vec<FileEntry>, path: &EntryPath) -> bool {
    if let Some(index) = entries.iter().position(|entry| &entry.path == path) {
        entries.remove(index);
        return true;
    }
    entries
        .iter_mut()
        .any(|entry| remove_entry_at(&mut entry.children, path))
}

pub(super) fn test_entry(
    path: &str,
    name: &str,
    kind: FileKind,
    children: Vec<FileEntry>,
) -> FileEntry {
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

pub(super) struct FakeOpener {
    pub(super) shelf: Arc<FakeShelf>,
    pub(super) roots: Mutex<Vec<PathBuf>>,
    pub(super) error: Mutex<Option<BrowseError>>,
}

impl FakeOpener {
    pub(super) fn set_error(&self, error: Option<BrowseError>) {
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
