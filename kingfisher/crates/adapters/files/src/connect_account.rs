//! Files for received games until they are in a database.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use kingfisher_app::connect_account::{
    AccountError, AccountKey, DownloadCursor, GameInbox, PgnSink,
};

/// One PGN file per account in a folder of the profile.
#[derive(Clone, Debug)]
pub struct InboxFolder {
    folder: PathBuf,
}

impl InboxFolder {
    /// Keeps the files in `folder`, which is created when needed.
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }
}

impl GameInbox for InboxFolder {
    fn open(&self, account: &AccountKey) -> Result<(PathBuf, Arc<dyn PgnSink>), AccountError> {
        let name = format!("{}-{}.pgn", account.provider.as_str(), account.username);
        let path = self.folder.join(name);
        let file = fs::create_dir_all(&self.folder).and_then(|()| File::create(&path));
        let file = file.map_err(|_| AccountError::Storage)?;
        Ok((path, Arc::new(GameFile(Mutex::new(file)))))
    }

    fn remove(&self, file: &Path) {
        // A file left behind is replaced by the next download.
        let _removed = fs::remove_file(file);
    }
}

struct GameFile(Mutex<File>);

impl PgnSink for GameFile {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        let mut file = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        file.write_all(chunk).map_err(|_| AccountError::Storage)
    }

    fn checkpoint(&self, _: DownloadCursor) -> Result<(), AccountError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use kingfisher_app::connect_account::Provider;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn games_wait_in_one_file_per_account_and_a_new_download_starts_empty() {
        let dir = tempdir().expect("temp");
        let inbox = InboxFolder::new(dir.path().join("inbox"));
        let mut files = Vec::new();
        for provider in [Provider::Lichess, Provider::ChessCom] {
            let account = AccountKey::new(provider, "Alice");
            for text in ["old", "1. e4 *\n"] {
                let (path, sink) = inbox.open(&account).expect("opened");
                sink.write(text.as_bytes()).expect("written");
                sink.write(b"\n").expect("written");
                sink.checkpoint(DownloadCursor::new(1)).expect("noted");
                files.push(path);
            }
            let path = files.last().expect("path");
            assert_eq!(fs::read(path).expect("read"), b"1. e4 *\n\n");
        }
        files.dedup();
        let [lichess, chess_com] = files.as_slice() else {
            panic!("{files:?}");
        };
        inbox.remove(lichess);
        assert!(!lichess.exists() && chess_com.exists());
        inbox.remove(lichess);
    }

    #[test]
    fn a_folder_that_cannot_be_used_is_reported() {
        let dir = tempdir().expect("temp");
        let blocker = dir.path().join("file");
        File::create(&blocker).expect("blocker");
        let inbox = InboxFolder::new(blocker);
        let opened = inbox.open(&AccountKey::new(Provider::Lichess, "Alice"));
        assert_eq!(opened.err(), Some(AccountError::Storage));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_is_reported() {
        let file = File::options().write(true).open("/dev/full").expect("full");
        let sink = GameFile(Mutex::new(file));
        assert_eq!(sink.write(b"1. e4 *"), Err(AccountError::Storage));
    }
}
