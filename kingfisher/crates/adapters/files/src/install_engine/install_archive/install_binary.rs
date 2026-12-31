//! Installing a plain engine binary inside its own folder.

use std::fs::{self, File};
use std::path::PathBuf;

use kingfisher_app::install_engine::EngineError;

use super::EngineLayout;
use super::check_archive::{Budget, InstallGuard, copy_limited, prepare_file, unique_temp};
use super::read_archive::{ArchiveSource, set_executable};
use super::{finish_install, verify_binary};

pub(super) fn install_plain(
    source: &ArchiveSource,
    layout: &EngineLayout,
    budget: &mut Budget,
    guard: &mut InstallGuard,
) -> Result<PathBuf, EngineError> {
    let staging = unique_temp(&layout.root, "engine-file");
    fs::create_dir(&staging).map_err(|_| EngineError::Storage)?;
    guard.staging = Some(staging.clone());
    let relative = layout.plain_binary();
    let target = staging.join(&relative);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|_| EngineError::Storage)?;
    }
    let mut out = prepare_file(&target)?;
    let file = File::open(source.path()).map_err(|_| EngineError::Storage)?;
    copy_limited(file, &mut out, budget, None)?;
    budget.check_cancel()?;
    set_executable(&target)?;
    verify_binary(&target, &layout.entry.path)?;
    finish_install(layout, &staging, &relative, guard)
}
