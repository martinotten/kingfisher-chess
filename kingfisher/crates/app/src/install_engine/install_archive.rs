//! Unpacks a downloaded engine archive into a fresh folder and moves it into place.

mod install_binary;
mod limit_unpacking;
mod unpack_archive;

#[cfg(test)]
mod tests;

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use super::error::EngineError;
use super::parse_catalog::EngineEntry;
use crate::run_jobs::Cancel;
use install_binary::install_plain;
use limit_unpacking::{Budget, InstallGuard, ensure_fresh_target, unique_temp};
use unpack_archive::{
    ArchiveKind, archive_kind, set_executable, unpack_tar, unpack_zip, validate_entry_path,
};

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
    let kind = archive_kind(&entry.download_url);
    if kind == ArchiveKind::Plain {
        return install_plain(archive, engines_root, &parts, &mut budget, &mut guard);
    }
    let top_target = (parts.len() > 1).then(|| engines_root.join(&parts[0]));
    if let Some(target) = &top_target {
        ensure_fresh_target(target)?;
    }
    let staging = unique_temp(engines_root, "engine-extract");
    fs::create_dir(&staging).map_err(|_| EngineError::Storage)?;
    guard.staging = Some(staging.clone());
    let strip_top = (parts.len() > 1).then_some(parts[0].as_str());
    unpack_archive_file(kind, archive, &staging, strip_top, &mut budget)?;
    budget.check_cancel()?;
    finish_archive_install(
        entry,
        engines_root,
        &parts,
        &staging,
        top_target,
        &mut guard,
    )
}

fn unpack_archive_file(
    kind: ArchiveKind,
    archive: &Path,
    staging: &Path,
    strip_top: Option<&str>,
    budget: &mut Budget,
) -> Result<(), EngineError> {
    match kind {
        ArchiveKind::Zip => unpack_zip(archive, staging, strip_top, budget),
        ArchiveKind::Tar => {
            let file = File::open(archive).map_err(|_| EngineError::Storage)?;
            unpack_tar(file, staging, strip_top, budget)
        }
        ArchiveKind::TarGz => {
            let file = File::open(archive).map_err(|_| EngineError::Storage)?;
            unpack_tar(GzDecoder::new(file), staging, strip_top, budget)
        }
        ArchiveKind::Plain => Ok(()),
    }
}

fn finish_archive_install(
    entry: &EngineEntry,
    engines_root: &Path,
    parts: &[String],
    staging: &Path,
    top_target: Option<PathBuf>,
    guard: &mut InstallGuard,
) -> Result<PathBuf, EngineError> {
    if parts.len() > 1 {
        let relative = PathBuf::from_iter(&parts[1..]);
        let staged_binary = staging.join(&relative);
        let target_dir = top_target.ok_or(EngineError::Storage)?;
        verify_binary(&staged_binary, &entry.path)?;
        set_executable(&staged_binary)?;
        ensure_fresh_target(&target_dir)?;
        fs::rename(staging, &target_dir).map_err(|_| EngineError::Storage)?;
        guard.staging = None;
        return Ok(target_dir.join(relative));
    }
    let staged_binary = staging.join(&parts[0]);
    verify_binary(&staged_binary, &entry.path)?;
    set_executable(&staged_binary)?;
    let target = engines_root.join(&parts[0]);
    ensure_fresh_target(&target)?;
    fs::rename(&staged_binary, &target).map_err(|_| EngineError::Storage)?;
    Ok(target)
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
    let archive = archive_kind(&entry.download_url) != ArchiveKind::Plain;
    match parts.as_deref() {
        Some(parts) if archive && parts.len() > 1 => (engines_root.join(&parts[0]), true),
        _ => (binary.to_path_buf(), false),
    }
}
