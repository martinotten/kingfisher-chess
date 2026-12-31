//! Unpacks a downloaded engine archive into a fresh folder and moves it into place.

pub(super) mod check_archive;
mod install_binary;
pub(super) mod read_archive;

use std::fs;
use std::path::{Path, PathBuf};

use kingfisher_app::install_engine::{EngineEntry, EngineError};
use kingfisher_app::run_jobs::Cancel;

use check_archive::{Budget, InstallGuard, ensure_fresh_target, unique_temp};
use install_binary::install_plain;
use read_archive::{ArchiveKind, ArchiveSource, set_executable, validate_entry_path};

/// Validated destination of an installed engine below the engines root.
pub(super) struct EngineLayout {
    pub(super) root: PathBuf,
    pub(super) entry: EngineEntry,
    pub(super) parts: Vec<String>,
}

impl EngineLayout {
    fn new(root: &Path, entry: &EngineEntry, parts: Vec<String>) -> Self {
        Self {
            root: root.to_path_buf(),
            entry: entry.clone(),
            parts,
        }
    }

    fn nested(&self) -> bool {
        self.parts.len() > 1
    }

    fn top(&self) -> Option<&str> {
        self.parts.first().map(String::as_str)
    }

    /// Relative binary path inside an installed archive folder.
    fn archive_binary(&self) -> PathBuf {
        let rest = if self.nested() {
            self.parts.get(1..).unwrap_or_default()
        } else {
            &self.parts[..]
        };
        PathBuf::from_iter(rest)
    }

    /// Relative binary path inside a plain install folder.
    fn plain_binary(&self) -> PathBuf {
        PathBuf::from_iter(&self.parts)
    }
}

/// Installs a downloaded engine archive or binary and returns its executable path.
///
/// Every install gets its own folder below `engines_root` named after the
/// catalogue engine and version, with a numeric suffix when that name is taken.
/// The archive is always removed, and any partial staging folder is deleted.
///
/// # Errors
///
/// Returns an error for unsafe or oversized archives, a destination that already
/// exists, cancellation, or storage failures.
pub fn install_archive(
    archive: &Path,
    entry: &EngineEntry,
    engines_root: &Path,
    cancel: Cancel,
) -> Result<PathBuf, EngineError> {
    let mut guard = InstallGuard::new(archive.to_path_buf());
    let mut budget = Budget::new(cancel);
    budget.check_cancel()?;
    let parts = validate_entry_path(&entry.path)?;
    fs::create_dir_all(engines_root).map_err(|_| EngineError::Storage)?;
    let source = ArchiveSource::new(archive, entry);
    let layout = EngineLayout::new(engines_root, entry, parts);
    if source.kind() == ArchiveKind::Plain {
        return install_plain(&source, &layout, &mut budget, &mut guard);
    }
    let staging = unique_temp(&layout.root, "engine-extract");
    fs::create_dir(&staging).map_err(|_| EngineError::Storage)?;
    guard.staging = Some(staging.clone());
    let strip_top = layout.nested().then(|| layout.top()).flatten();
    source.unpack(&staging, strip_top, &mut budget)?;
    budget.check_cancel()?;
    let relative = layout.archive_binary();
    let staged_binary = staging.join(&relative);
    verify_binary(&staged_binary, &entry.path)?;
    set_executable(&staged_binary)?;
    finish_install(&layout, &staging, &relative, &mut guard)
}

fn finish_install(
    layout: &EngineLayout,
    staging: &Path,
    relative: &Path,
    guard: &mut InstallGuard,
) -> Result<PathBuf, EngineError> {
    let folder = choose_install_folder(&layout.root, &install_folder_name(&layout.entry))?;
    ensure_fresh_target(&folder)?;
    fs::rename(staging, &folder).map_err(|_| EngineError::Storage)?;
    guard.staging = None;
    Ok(folder.join(relative))
}

fn install_folder_name(entry: &EngineEntry) -> String {
    let name: String = entry
        .name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect();
    let version: String = entry
        .version
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
        .collect();
    if version.is_empty() {
        name
    } else {
        format!("{name}-{version}")
    }
}

fn choose_install_folder(root: &Path, base: &str) -> Result<PathBuf, EngineError> {
    for attempt in 1..10_000 {
        let name = if attempt == 1 {
            base.to_owned()
        } else {
            format!("{base}-{attempt}")
        };
        let candidate = root.join(name);
        if fs::symlink_metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    Err(EngineError::Storage)
}

fn verify_binary(path: &Path, entry_path: &str) -> Result<(), EngineError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| EngineError::MissingEngineBinary(entry_path.to_owned()))?;
    if !metadata.is_file() {
        return Err(EngineError::MissingEngineBinary(entry_path.to_owned()));
    }
    Ok(())
}

/// Where a successfully installed engine lives and what to remove with it.
pub fn installed_cleanup(
    _entry: &EngineEntry,
    binary: &Path,
    engines_root: &Path,
) -> (PathBuf, bool) {
    if let Ok(relative) = binary.strip_prefix(engines_root)
        && let Some(first) = relative.components().next()
    {
        let folder = engines_root.join(first.as_os_str());
        if folder != binary {
            return (folder, true);
        }
    }
    (binary.to_path_buf(), false)
}
