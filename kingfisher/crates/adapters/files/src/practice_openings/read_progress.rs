//! Loads stored progress and follows a repertoire whose file was renamed.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kingfisher_app::practice_openings::{
    PositionKey, PracticeError, PracticeNotice, ProgressLoad, RepertoireProgress,
};

use super::FilePracticeStore;
use super::encode_file::{Decoded, content_hash, decode, is_progress_file_name, progress_path};
use super::move_aside::{Reason, quarantine};

pub(super) fn load(
    store: &FilePracticeStore,
    path: &Path,
    pgn: &str,
    keys: &[PositionKey],
) -> Result<ProgressLoad, PracticeError> {
    let _guard = store.lock();
    let target = progress_path(&store.profile_dir, path);
    match fs::read(&target) {
        Ok(bytes) => read_existing(&target, &bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            adopt_other_file(store, &target, &content_hash(pgn), keys)
        }
        Err(source) => Err(PracticeError::Read {
            path: target,
            source,
        }),
    }
}

fn read_existing(target: &Path, bytes: &[u8]) -> Result<ProgressLoad, PracticeError> {
    match decode(bytes) {
        Decoded::Current { progress, .. } => Ok(ProgressLoad {
            progress,
            notice: None,
        }),
        Decoded::Newer(version) => {
            let backup = quarantine(target, Reason::Newer(version))?;
            Ok(ProgressLoad {
                progress: RepertoireProgress::default(),
                notice: Some(PracticeNotice::NewerVersion {
                    path: target.to_path_buf(),
                    version,
                    backup,
                }),
            })
        }
        Decoded::Invalid => {
            let backup = quarantine(target, Reason::Unreadable)?;
            Ok(ProgressLoad {
                progress: RepertoireProgress::default(),
                notice: Some(PracticeNotice::UnreadableFile {
                    path: target.to_path_buf(),
                    backup,
                }),
            })
        }
    }
}

pub(super) struct Candidate {
    pub(super) path: PathBuf,
    pub(super) progress: RepertoireProgress,
    pub(super) matches_content: bool,
    pub(super) overlap: usize,
}

pub(super) fn adopt_other_file(
    store: &FilePracticeStore,
    target: &Path,
    wanted_content: &str,
    keys: &[PositionKey],
) -> Result<ProgressLoad, PracticeError> {
    let candidates = match scan_candidates(store, target, wanted_content, keys) {
        Ok(candidates) => candidates,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(ProgressLoad {
                progress: RepertoireProgress::default(),
                notice: None,
            });
        }
        Err(source) => {
            return Err(PracticeError::Read {
                path: store.profile_dir.clone(),
                source,
            });
        }
    };
    let Some(best) = pick_candidate(candidates) else {
        return Ok(ProgressLoad {
            progress: RepertoireProgress::default(),
            notice: None,
        });
    };
    let source_path = best.path.clone();
    fs::rename(&source_path, target).map_err(|source| PracticeError::Backup {
        path: source_path,
        source,
    })?;
    Ok(ProgressLoad {
        progress: best.progress,
        notice: None,
    })
}

pub(super) fn scan_candidates(
    store: &FilePracticeStore,
    target: &Path,
    wanted_content: &str,
    keys: &[PositionKey],
) -> io::Result<Vec<Candidate>> {
    let wanted: BTreeSet<&PositionKey> = keys.iter().collect();
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(&store.profile_dir)? {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if path != target && is_progress_file_name(&name) {
            paths.push(path);
        }
    }
    paths.sort();
    let mut candidates = Vec::new();
    for path in paths {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Decoded::Current { content, progress } = decode(&bytes) else {
            continue;
        };
        let overlap = progress
            .cards
            .keys()
            .filter(|key| wanted.contains(key))
            .count();
        if content == wanted_content || overlap > 0 {
            candidates.push(Candidate {
                path,
                progress,
                matches_content: content == wanted_content,
                overlap,
            });
        }
    }
    Ok(candidates)
}

pub(super) fn pick_candidate(candidates: Vec<Candidate>) -> Option<Candidate> {
    let mut best: Option<Candidate> = None;
    for candidate in candidates {
        let replace = match &best {
            None => true,
            Some(current) => {
                if candidate.matches_content != current.matches_content {
                    candidate.matches_content
                } else {
                    candidate.overlap > current.overlap
                }
            }
        };
        if replace {
            best = Some(candidate);
        }
    }
    best
}
