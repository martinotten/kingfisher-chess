//! Installing a plain engine binary without an archive.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use super::super::error::EngineError;
use super::limit_unpacking::{
    Budget, InstallGuard, copy_limited, ensure_fresh_target, prepare_file, unique_temp,
};
use super::unpack_archive::set_executable;

pub(super) fn install_plain(
    archive: &Path,
    engines_root: &Path,
    parts: &[String],
    budget: &mut Budget,
    guard: &mut InstallGuard,
) -> Result<PathBuf, EngineError> {
    let mut target = engines_root.to_path_buf();
    for part in parts {
        target.push(part);
    }
    ensure_fresh_target(&target)?;
    let Some(parent) = target.parent() else {
        return Err(EngineError::Storage);
    };
    fs::create_dir_all(parent).map_err(|_| EngineError::Storage)?;
    let temp = unique_temp(parent, "engine-file");
    let mut out = prepare_file(&temp)?;
    guard.staging = Some(temp.clone());
    let file = File::open(archive).map_err(|_| EngineError::Storage)?;
    copy_limited(file, &mut out, budget, None)?;
    budget.check_cancel()?;
    set_executable(&temp)?;
    ensure_fresh_target(&target)?;
    fs::rename(&temp, &target).map_err(|_| EngineError::Storage)?;
    guard.staging = None;
    Ok(target)
}
