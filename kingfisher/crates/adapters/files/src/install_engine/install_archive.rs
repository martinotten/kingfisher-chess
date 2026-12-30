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
    pub(super) parts: Vec<String>,
}

impl EngineLayout {
    fn new(root: &Path, parts: Vec<String>) -> Self {
        Self {
            root: root.to_path_buf(),
            parts,
        }
    }

    fn top(&self) -> Option<&str> {
        self.parts.first().map(String::as_str)
    }

    fn rest(&self) -> &[String] {
        self.parts.get(1..).unwrap_or_default()
    }

    fn joined(&self) -> PathBuf {
        let mut target = self.root.clone();
        for part in &self.parts {
            target.push(part);
        }
        target
    }
}

struct StagedArchive<'a> {
    entry: &'a EngineEntry,
    layout: &'a EngineLayout,
    staging: &'a Path,
    top_target: Option<PathBuf>,
}

impl StagedArchive<'_> {
    fn finish(self) -> Result<PathBuf, EngineError> {
        let (top, rest) = self
            .layout
            .parts
            .split_first()
            .ok_or(EngineError::Storage)?;
        if rest.is_empty() {
            let staged = self.staging.join(top);
            verify_binary(&staged, &self.entry.path)?;
            set_executable(&staged)?;
            let target = self.layout.root.join(top);
            ensure_fresh_target(&target)?;
            fs::rename(&staged, &target).map_err(|_| EngineError::Storage)?;
            return Ok(target);
        }
        let relative = PathBuf::from_iter(rest);
        let staged = self.staging.join(&relative);
        verify_binary(&staged, &self.entry.path)?;
        set_executable(&staged)?;
        let target_dir = self.top_target.ok_or(EngineError::Storage)?;
        ensure_fresh_target(&target_dir)?;
        fs::rename(self.staging, &target_dir).map_err(|_| EngineError::Storage)?;
        Ok(target_dir.join(relative))
    }
}

/// Installs a downloaded engine archive or binary and returns its executable path.
///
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
    let layout = EngineLayout::new(engines_root, parts);
    if source.kind() == ArchiveKind::Plain {
        return install_plain(&source, &layout, &mut budget, &mut guard);
    }
    let nested = !layout.rest().is_empty();
    let top_target = nested
        .then(|| layout.top().map(|top| layout.root.join(top)))
        .flatten();
    if let Some(target) = top_target.as_deref() {
        ensure_fresh_target(target)?;
    }
    let staging = unique_temp(&layout.root, "engine-extract");
    fs::create_dir(&staging).map_err(|_| EngineError::Storage)?;
    guard.staging = Some(staging.clone());
    let strip_top = nested.then(|| layout.top()).flatten();
    source.unpack(&staging, strip_top, &mut budget)?;
    budget.check_cancel()?;
    StagedArchive {
        entry,
        layout: &layout,
        staging: &staging,
        top_target,
    }
    .finish()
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
    entry: &EngineEntry,
    binary: &Path,
    engines_root: &Path,
) -> (PathBuf, bool) {
    let parts = validate_entry_path(&entry.path).ok();
    let archive = ArchiveSource::kind_for_url(&entry.download_url) != ArchiveKind::Plain;
    match parts.as_deref().and_then(|parts| {
        let (top, rest) = parts.split_first()?;
        (!rest.is_empty()).then_some(top)
    }) {
        Some(top) if archive => (engines_root.join(top), true),
        _ => (binary.to_path_buf(), false),
    }
}
