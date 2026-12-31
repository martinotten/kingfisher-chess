//! Startup fallbacks when a profile storage path or HTTP client is unavailable.

use std::io;
use std::path::Path;
use std::sync::Arc;

use kingfisher_app::browse_files::{
    BrowseError, EntryPath, FileEntry, FileKind, FileShelf, GameCounter, MoveEntry, NewFile,
    NewFolder, RenameEntry,
};
use kingfisher_app::install_engine::{DownloadedEngine, EngineEntry, EngineError, EngineTarget};
use kingfisher_files::browse_files::DiskShelf;
use kingfisher_ui::open_window::{DownloadEngines, OpenFileShelf};

/// A shelf that reports a storage error for every operation.
pub(super) struct UnavailableShelf;

impl FileShelf for UnavailableShelf {
    fn list(&self) -> Result<Vec<FileEntry>, BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn count_games(&self, _path: &EntryPath, _count: GameCounter) -> Result<u64, BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn create_file(&self, _request: &NewFile) -> Result<EntryPath, BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn create_folder(&self, _request: &NewFolder) -> Result<EntryPath, BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn rename(&self, _request: &RenameEntry) -> Result<EntryPath, BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn move_entry(&self, _request: &MoveEntry) -> Result<EntryPath, BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn duplicate(&self, _path: &EntryPath) -> Result<EntryPath, BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn delete(&self, _path: &EntryPath) -> Result<(), BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }

    fn set_kind(&self, _path: &EntryPath, _kind: FileKind) -> Result<(), BrowseError> {
        Err(BrowseError::Io(io::ErrorKind::Other))
    }
}

/// Opens disk shelves when the user chooses another folder.
pub(super) struct DiskShelves;

impl OpenFileShelf for DiskShelves {
    fn open(&self, root: &Path) -> Result<Arc<dyn FileShelf>, BrowseError> {
        Ok(Arc::new(DiskShelf::new(root)?))
    }
}

/// A downloads port used when the HTTP client could not be created.
pub(super) struct UnavailableDownloads;

impl DownloadEngines for UnavailableDownloads {
    fn list_catalogue(
        &self,
        _target: &EngineTarget,
        _cancel: kingfisher_app::run_jobs::Cancel,
    ) -> Result<Vec<EngineEntry>, EngineError> {
        Err(EngineError::Storage)
    }

    fn download_engine(
        &self,
        _entry: &EngineEntry,
        _progress: Arc<dyn Fn(u64) + Send + Sync>,
        _cancel: kingfisher_app::run_jobs::Cancel,
    ) -> Result<DownloadedEngine, EngineError> {
        Err(EngineError::Storage)
    }

    fn discard_download(&self, _download: &DownloadedEngine) -> Result<(), EngineError> {
        Err(EngineError::Storage)
    }

    fn trash_engine_folder(&self, _folder: &Path) -> Result<(), EngineError> {
        Err(EngineError::Trash)
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::cognitive_complexity,
        clippy::disallowed_methods,
        reason = "tests exercise every fallback port and seed a temporary file"
    )]

    use super::*;
    use kingfisher_app::run_jobs::Cancel;

    #[test]
    fn unavailable_shelf_reports_storage_errors_for_every_operation() {
        let shelf = UnavailableShelf;
        assert!(matches!(shelf.list(), Err(BrowseError::Io(_))));
        let path = EntryPath::root();
        let file_name = kingfisher_app::browse_files::FileName::new("x").expect("name");
        let file =
            NewFile::new(path.clone(), file_name.clone(), FileKind::Game, None).expect("file");
        let folder = NewFolder::new(path.clone(), file_name.clone());
        let rename = RenameEntry::new(path.clone(), file_name);
        let moved = MoveEntry::new(path.clone(), EntryPath::root());
        assert!(matches!(
            shelf.count_games(&path, |_| Ok(0)),
            Err(BrowseError::Io(_))
        ));
        assert!(matches!(shelf.create_file(&file), Err(BrowseError::Io(_))));
        assert!(matches!(
            shelf.create_folder(&folder),
            Err(BrowseError::Io(_))
        ));
        assert!(matches!(shelf.rename(&rename), Err(BrowseError::Io(_))));
        assert!(matches!(shelf.move_entry(&moved), Err(BrowseError::Io(_))));
        assert!(matches!(shelf.duplicate(&path), Err(BrowseError::Io(_))));
        assert!(matches!(shelf.delete(&path), Err(BrowseError::Io(_))));
        assert!(matches!(
            shelf.set_kind(&path, FileKind::Other),
            Err(BrowseError::Io(_))
        ));
    }

    #[test]
    fn disk_shelves_open_directories_and_reject_file_roots() {
        let dir = tempfile::tempdir().expect("tempdir");
        let opened = DiskShelves.open(dir.path()).expect("open");
        assert!(opened.list().is_ok());
        let file = dir.path().join("file");
        std::fs::write(&file, b"x").expect("file");
        assert!(matches!(
            DiskShelves.open(&file),
            Err(BrowseError::NotRegularFile)
        ));
    }

    #[test]
    fn unavailable_downloads_report_storage_failure() {
        let downloads = UnavailableDownloads;
        let target = EngineTarget::new("linux", false).expect("target");
        assert_eq!(
            downloads.list_catalogue(&target, Cancel::new()),
            Err(EngineError::Storage)
        );
        let entry = EngineEntry {
            name: "x".to_owned(),
            version: "1".to_owned(),
            os: "linux".to_owned(),
            bmi2: false,
            image: None,
            download_url: "https://example.test/a".to_owned(),
            path: "x".to_owned(),
            elo: None,
            download_size: None,
            checksum: None,
        };
        assert_eq!(
            downloads.download_engine(&entry, Arc::new(|_| {}), Cancel::new()),
            Err(EngineError::Storage)
        );
        assert_eq!(
            downloads.discard_download(&DownloadedEngine::new(std::path::PathBuf::from("/x"), 0)),
            Err(EngineError::Storage)
        );
        assert_eq!(
            downloads.trash_engine_folder(std::path::Path::new("/x")),
            Err(EngineError::Trash)
        );
    }
}
