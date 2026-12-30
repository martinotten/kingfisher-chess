//! Keeps an unreadable or newer progress file aside under a free name.

use std::fs;
use std::path::{Path, PathBuf};

use kingfisher_app::practice_openings::PracticeError;

#[derive(Clone, Copy)]
pub(super) enum Reason {
    Unreadable,
    Newer(u64),
}

pub(super) fn quarantine(path: &Path, reason: Reason) -> Result<PathBuf, PracticeError> {
    let backup = next_backup_path(path, reason);
    fs::rename(path, &backup).map_err(|source| PracticeError::Backup {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(backup)
}

fn next_backup_path(path: &Path, reason: Reason) -> PathBuf {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("practice-openings.json");
    let suffix = match reason {
        Reason::Unreadable => "unreadable".to_owned(),
        Reason::Newer(version) => format!("newer-v{version}"),
    };
    let mut number = 1_u64;
    loop {
        let candidate = parent.join(format!("{name}.{suffix}-{number}"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
        number = number.saturating_add(1);
    }
}
