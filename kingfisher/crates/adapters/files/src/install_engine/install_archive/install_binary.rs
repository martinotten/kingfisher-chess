//! Installing a plain engine binary without an archive.

use std::fs::{self, File};
use std::path::PathBuf;

use kingfisher_app::install_engine::EngineError;

use super::EngineLayout;
use super::check_archive::{
    Budget, InstallGuard, copy_limited, ensure_fresh_target, prepare_file, unique_temp,
};
use super::read_archive::{ArchiveSource, set_executable};

pub(super) fn install_plain(
    source: &ArchiveSource,
    layout: &EngineLayout,
    budget: &mut Budget,
    guard: &mut InstallGuard,
) -> Result<PathBuf, EngineError> {
    let target = layout.joined();
    ensure_fresh_target(&target)?;
    let parent = target.parent().unwrap_or_else(|| std::path::Path::new("."));
    fs::create_dir_all(parent).map_err(|_| EngineError::Storage)?;
    let temp = unique_temp(parent, "engine-file");
    let mut out = prepare_file(&temp)?;
    guard.staging = Some(temp.clone());
    let file = File::open(source.path()).map_err(|_| EngineError::Storage)?;
    copy_limited(file, &mut out, budget, None)?;
    budget.check_cancel()?;
    set_executable(&temp)?;
    ensure_fresh_target(&target)?;
    fs::rename(&temp, &target).map_err(|_| EngineError::Storage)?;
    guard.staging = None;
    Ok(target)
}
