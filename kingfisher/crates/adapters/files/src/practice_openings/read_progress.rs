//! Loads stored progress and follows a renamed repertoire file.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kingfisher_app::practice_openings::{
    PositionKey, PracticeError, PracticeNotice, ProgressLoad, RepertoireProgress, RepertoireRef,
};
use shakmaty::Color;

use super::FilePracticeStore;
use super::encode_file::{Decoded, content_hash, decode, is_progress_file_name, progress_path};
use super::move_aside::{Reason, quarantine};

pub(super) fn load(
    store: &FilePracticeStore,
    repertoire: RepertoireRef<'_>,
    keys: &[PositionKey],
) -> Result<ProgressLoad, PracticeError> {
    let _guard = store.lock();
    let target = progress_path(&store.profile_dir, repertoire.path, repertoire.color);
    match fs::read(&target) {
        Ok(bytes) => read_existing(&target, &bytes, repertoire.color),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let query = CandidateQuery {
                target: &target,
                content: &content_hash(repertoire.pgn),
                color: repertoire.color,
                keys,
            };
            adopt_other_file(store, &query)
        }
        Err(source) => Err(PracticeError::Read {
            path: target,
            source,
        }),
    }
}

fn read_existing(target: &Path, bytes: &[u8], color: Color) -> Result<ProgressLoad, PracticeError> {
    match decode(bytes) {
        Decoded::Current {
            color: stored_color,
            progress,
            ..
        } if stored_color == color => Ok(ProgressLoad {
            progress,
            notice: None,
        }),
        Decoded::Newer(version) => Ok(ProgressLoad {
            progress: RepertoireProgress::default(),
            notice: Some(PracticeNotice::NewerVersion {
                path: target.to_path_buf(),
                version,
            }),
        }),
        Decoded::Current { .. } | Decoded::Invalid => {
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

pub(super) struct CandidateQuery<'a> {
    pub(super) target: &'a Path,
    pub(super) content: &'a str,
    pub(super) color: Color,
    pub(super) keys: &'a [PositionKey],
}

pub(super) fn adopt_other_file(
    store: &FilePracticeStore,
    query: &CandidateQuery<'_>,
) -> Result<ProgressLoad, PracticeError> {
    let candidates = match scan_candidates(store, query) {
        Ok(candidates) => candidates,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(empty_load());
        }
        Err(source) => {
            return Err(PracticeError::Read {
                path: store.profile_dir.clone(),
                source,
            });
        }
    };
    let Some(best) = pick_candidate(candidates) else {
        return Ok(empty_load());
    };
    let source_path = best.path.clone();
    fs::copy(&source_path, query.target).map_err(|source| PracticeError::Backup {
        path: source_path,
        source,
    })?;
    Ok(ProgressLoad {
        progress: best.progress,
        notice: None,
    })
}

fn empty_load() -> ProgressLoad {
    ProgressLoad {
        progress: RepertoireProgress::default(),
        notice: None,
    }
}

pub(super) fn scan_candidates(
    store: &FilePracticeStore,
    query: &CandidateQuery<'_>,
) -> io::Result<Vec<Candidate>> {
    let wanted: BTreeSet<&PositionKey> = query.keys.iter().collect();
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(&store.profile_dir)? {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if path != query.target && is_progress_file_name(&name) {
            paths.push(path);
        }
    }
    paths.sort();
    let mut candidates = Vec::new();
    for path in paths {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Decoded::Current {
            source,
            color: stored_color,
            content,
            progress,
        } = decode(&bytes)
        else {
            continue;
        };
        if stored_color != query.color || !old_source_is_gone(&source) {
            continue;
        }
        let overlap = progress
            .cards
            .keys()
            .filter(|key| wanted.contains(key))
            .count();
        let smaller = progress.cards.len().min(query.keys.len());
        let matches_content = content == query.content;
        let enough_overlap = smaller > 0 && overlap.saturating_mul(2) >= smaller;
        if matches_content || enough_overlap {
            candidates.push(Candidate {
                path,
                progress,
                matches_content,
                overlap,
            });
        }
    }
    Ok(candidates)
}

pub(super) fn old_source_is_gone(source: &str) -> bool {
    if source.is_empty() {
        return false;
    }
    match fs::symlink_metadata(Path::new(source)) {
        Ok(_) => false,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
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
