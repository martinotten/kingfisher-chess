//! Archive format detection and safe unpacking for engines.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use kingfisher_app::install_engine::{EngineEntry, EngineError};

use super::check_archive::{Budget, copy_limited, prepare_file};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArchiveKind {
    Zip,
    Tar,
    TarGz,
    Plain,
}

pub(crate) struct ArchiveSource {
    kind: ArchiveKind,
    path: PathBuf,
}

impl ArchiveSource {
    pub(crate) fn new(path: &Path, entry: &EngineEntry) -> Self {
        Self {
            kind: Self::kind_for_url(&entry.download_url),
            path: path.to_path_buf(),
        }
    }

    pub(super) fn kind(&self) -> ArchiveKind {
        self.kind
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn kind_for_url(url: &str) -> ArchiveKind {
        let path = url
            .split(['?', '#'])
            .next()
            .unwrap_or(url)
            .to_ascii_lowercase();
        if path.ends_with(".tar.gz") {
            ArchiveKind::TarGz
        } else if path.ends_with(".tar") {
            ArchiveKind::Tar
        } else if path.ends_with(".zip") {
            ArchiveKind::Zip
        } else {
            ArchiveKind::Plain
        }
    }

    pub(crate) fn unpack(
        &self,
        staging: &Path,
        strip_top: Option<&str>,
        budget: &mut Budget,
    ) -> Result<(), EngineError> {
        match self.kind {
            ArchiveKind::Zip => unpack_zip(&self.path, staging, strip_top, budget),
            ArchiveKind::Tar => {
                let file = File::open(&self.path).map_err(|_| EngineError::Storage)?;
                unpack_tar(file, staging, strip_top, budget)
            }
            ArchiveKind::TarGz => {
                let file = File::open(&self.path).map_err(|_| EngineError::Storage)?;
                unpack_tar(
                    flate2::read::GzDecoder::new(file),
                    staging,
                    strip_top,
                    budget,
                )
            }
            ArchiveKind::Plain => Ok(()),
        }
    }
}

fn valid_components(raw: &str) -> Option<Vec<&str>> {
    if raw.is_empty()
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.contains('\\')
        || raw.contains(':')
    {
        return None;
    }
    let trimmed = raw.trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return None;
    }
    Some(parts)
}

pub(super) fn validate_entry_path(raw: &str) -> Result<Vec<String>, EngineError> {
    valid_components(raw)
        .map(|parts| parts.into_iter().map(str::to_owned).collect())
        .ok_or_else(|| EngineError::InvalidInstallPath(raw.to_owned()))
}

fn map_archive_path(raw: &str, strip_top: Option<&str>) -> Result<Option<PathBuf>, EngineError> {
    let trimmed = raw.trim_end_matches('/');
    let parts = valid_components(trimmed).ok_or(EngineError::UnsafeArchive)?;
    let parts = match strip_top {
        Some(top) => {
            if parts.first().copied() != Some(top) {
                return Err(EngineError::UnsafeArchive);
            }
            parts.get(1..).unwrap_or_default()
        }
        None => &parts[..],
    };
    if parts.is_empty() {
        return Ok(None);
    }
    let mut path = PathBuf::new();
    for part in parts {
        path.push(part);
    }
    Ok(Some(path))
}

pub(super) fn unpack_zip(
    archive: &Path,
    staging: &Path,
    strip_top: Option<&str>,
    budget: &mut Budget,
) -> Result<(), EngineError> {
    let file = File::open(archive).map_err(|_| EngineError::Storage)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| EngineError::UnsafeArchive)?;
    for index in 0..zip.len() {
        budget.add_entry()?;
        let mut entry = zip
            .by_index(index)
            .map_err(|_| EngineError::UnsafeArchive)?;
        let raw = entry
            .name()
            .map_err(|_| EngineError::UnsafeArchive)?
            .into_owned();
        let Some(relative) = map_archive_path(&raw, strip_top)? else {
            continue;
        };
        if entry.is_dir() || raw.ends_with('/') {
            fs::create_dir_all(staging.join(relative)).map_err(|_| EngineError::Storage)?;
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(EngineError::UnsafeArchive);
        }
        let target = staging.join(relative);
        let size = entry.size();
        let mut out = prepare_file(&target)?;
        copy_limited(&mut entry, &mut out, budget, Some(size))?;
    }
    Ok(())
}

pub(super) fn unpack_tar<R: std::io::Read>(
    reader: R,
    staging: &Path,
    strip_top: Option<&str>,
    budget: &mut Budget,
) -> Result<(), EngineError> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(|_| EngineError::UnsafeArchive)?;
    for entry in entries {
        budget.add_entry()?;
        let mut entry = entry.map_err(|_| EngineError::UnsafeArchive)?;
        let kind = entry.header().entry_type();
        if matches!(kind, tar::EntryType::Symlink | tar::EntryType::Link) {
            return Err(EngineError::UnsafeArchive);
        }
        let is_dir = kind.is_dir();
        let is_file = kind.is_file();
        if !is_dir && !is_file {
            return Err(EngineError::UnsafeArchive);
        }
        let raw = entry
            .path()
            .map_err(|_| EngineError::UnsafeArchive)?
            .to_string_lossy()
            .into_owned();
        let Some(relative) = map_archive_path(&raw, strip_top)? else {
            continue;
        };
        let target = staging.join(relative);
        if is_dir {
            fs::create_dir_all(&target).map_err(|_| EngineError::Storage)?;
            continue;
        }
        let size = entry
            .header()
            .size()
            .map_err(|_| EngineError::UnsafeArchive)?;
        let mut out = prepare_file(&target)?;
        copy_limited(&mut entry, &mut out, budget, Some(size))?;
    }
    Ok(())
}

pub(super) fn set_executable(path: &Path) -> Result<(), EngineError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)
            .map_err(|_| EngineError::Storage)?
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).map_err(|_| EngineError::Storage)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
