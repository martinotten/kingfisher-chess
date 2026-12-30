//! Encoding and decoding of stored repertoire progress files.

use std::path::{Path, PathBuf};

use kingfisher_app::practice_openings::{
    PROGRESS_VERSION, PracticeError, RepertoireProgress,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const FILE_PREFIX: &str = "practice-openings-";
const FILE_SUFFIX: &str = ".json";

#[derive(Serialize, Deserialize)]
struct StoredFile {
    version: u64,
    content: String,
    progress: RepertoireProgress,
}

pub(super) enum Decoded {
    Current {
        content: String,
        progress: RepertoireProgress,
    },
    Newer(u64),
    Invalid,
}

pub(super) fn progress_path(profile_dir: &Path, repertoire_path: &Path) -> PathBuf {
    let hash = hash_text(repertoire_path.to_string_lossy().as_bytes());
    profile_dir.join(format!("{FILE_PREFIX}{hash}{FILE_SUFFIX}"))
}

pub(super) fn content_hash(pgn: &str) -> String {
    hash_text(pgn.as_bytes())
}

pub(super) fn encode(
    path: &Path,
    pgn: &str,
    progress: &RepertoireProgress,
) -> Result<Vec<u8>, PracticeError> {
    let _ = path;
    let file = StoredFile {
        version: PROGRESS_VERSION,
        content: content_hash(pgn),
        progress: progress.clone(),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn decode(bytes: &[u8]) -> Decoded {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Decoded::Invalid;
    };
    let Some(version) = value.get("version").and_then(serde_json::Value::as_u64) else {
        return Decoded::Invalid;
    };
    if version > PROGRESS_VERSION {
        return Decoded::Newer(version);
    }
    if version != PROGRESS_VERSION {
        return Decoded::Invalid;
    }
    match serde_json::from_value::<StoredFile>(value) {
        Ok(file) => Decoded::Current {
            content: file.content,
            progress: file.progress,
        },
        Err(_) => Decoded::Invalid,
    }
}

pub(super) fn is_progress_file_name(name: &str) -> bool {
    name.starts_with(FILE_PREFIX) && name.ends_with(FILE_SUFFIX)
}

fn hash_text(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut text = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut text, "{byte:02x}");
    }
    text
}
