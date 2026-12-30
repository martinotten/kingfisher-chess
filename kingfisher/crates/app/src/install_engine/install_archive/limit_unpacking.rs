//! Entry and size budgets, temporary paths and cleanup for archive installs.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

use super::super::error::EngineError;

/// Maximum number of entries accepted from one archive.
pub(super) const MAX_ENTRIES: usize = 4096;
/// Maximum total bytes accepted after unpacking one archive.
pub(super) const MAX_UNPACKED_BYTES: u64 = 512 * 1024 * 1024;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

pub(super) struct InstallGuard {
    pub(super) archive: PathBuf,
    pub(super) staging: Option<PathBuf>,
}

impl InstallGuard {
    pub(super) fn new(archive: PathBuf) -> Self {
        Self {
            archive,
            staging: None,
        }
    }

    fn cleanup_staging(&mut self) {
        if let Some(path) = self.staging.take() {
            let is_dir = fs::symlink_metadata(&path)
                .map(|meta| meta.is_dir())
                .unwrap_or(false);
            if is_dir {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

impl Drop for InstallGuard {
    fn drop(&mut self) {
        self.cleanup_staging();
        let _ = fs::remove_file(&self.archive);
    }
}

pub(super) fn unique_temp(root: &Path, prefix: &str) -> PathBuf {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let p = std::process::id();
    loop {
        let count = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = root.join(format!(".{prefix}-{p}-{millis}-{count}"));
        if fs::symlink_metadata(&path).is_err() {
            return path;
        }
    }
}

pub(super) struct Budget {
    entries: usize,
    bytes: u64,
    cancel: Cancel,
}

impl Budget {
    pub(super) fn new(cancel: Cancel) -> Self {
        Self {
            entries: 0,
            bytes: 0,
            cancel,
        }
    }

    pub(super) fn add_entry(&mut self) -> Result<(), EngineError> {
        self.check_cancel()?;
        self.entries = self.entries.saturating_add(1);
        if self.entries > MAX_ENTRIES {
            return Err(EngineError::ArchiveTooLarge);
        }
        Ok(())
    }

    pub(super) fn add_size(&mut self, size: u64) -> Result<(), EngineError> {
        self.bytes = self.bytes.saturating_add(size);
        if self.bytes > MAX_UNPACKED_BYTES {
            return Err(EngineError::ArchiveTooLarge);
        }
        Ok(())
    }

    pub(super) fn check_declared(&self, size: u64) -> Result<(), EngineError> {
        if size > MAX_UNPACKED_BYTES {
            return Err(EngineError::ArchiveTooLarge);
        }
        Ok(())
    }

    pub(super) fn check_cancel(&self) -> Result<(), EngineError> {
        if self.cancel.is_cancelled() {
            return Err(EngineError::Request(RequestError::Cancelled));
        }
        Ok(())
    }
}

pub(super) fn ensure_fresh_target(target: &Path) -> Result<(), EngineError> {
    if fs::symlink_metadata(target).is_ok() {
        return Err(EngineError::AlreadyInstalled(target.to_path_buf()));
    }
    Ok(())
}

pub(super) fn copy_limited<R: Read>(
    mut reader: R,
    mut writer: impl Write,
    budget: &mut Budget,
    declared: Option<u64>,
) -> Result<u64, EngineError> {
    if let Some(size) = declared {
        budget.check_declared(size)?;
    }
    let mut buffer = [0u8; 16 * 1024];
    let mut written = 0u64;
    loop {
        budget.check_cancel()?;
        let read = reader.read(&mut buffer).map_err(|_| EngineError::Storage)?;
        if read == 0 {
            break;
        }
        written = written.saturating_add(read as u64);
        budget.add_size(read as u64)?;
        writer
            .write_all(&buffer[..read])
            .map_err(|_| EngineError::Storage)?;
    }
    Ok(written)
}

pub(super) fn prepare_file(path: &Path) -> Result<File, EngineError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| EngineError::Storage)?;
    }
    fs::File::create(path).map_err(|_| EngineError::Storage)
}
