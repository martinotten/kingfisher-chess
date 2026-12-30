//! Encoding and decoding of stored repertoire progress files.

use std::path::{Path, PathBuf};

use kingfisher_app::practice_openings::{
    PROGRESS_VERSION, PracticeError, RepertoireProgress, RepertoireRef,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shakmaty::Color;

const FILE_PREFIX: &str = "practice-openings-";
const FILE_SUFFIX: &str = ".json";

#[derive(Serialize, Deserialize)]
struct StoredFile {
    version: u64,
    source: String,
    color: String,
    content: String,
    progress: RepertoireProgress,
}

pub(super) enum Decoded {
    Current {
        source: String,
        color: Color,
        content: String,
        progress: RepertoireProgress,
    },
    Newer(u64),
    Invalid,
}

pub(super) fn progress_path(profile_dir: &Path, path: &Path, color: Color) -> PathBuf {
    let mut bytes = path.to_string_lossy().as_bytes().to_vec();
    bytes.push(0);
    bytes.extend_from_slice(color_name(color).as_bytes());
    let hash = hash_text(&bytes);
    profile_dir.join(format!("{FILE_PREFIX}{hash}{FILE_SUFFIX}"))
}

pub(super) fn content_hash(pgn: &str) -> String {
    hash_text(pgn.as_bytes())
}

pub(super) fn encode(
    repertoire: RepertoireRef<'_>,
    progress: &RepertoireProgress,
) -> Result<Vec<u8>, PracticeError> {
    let file = StoredFile {
        version: PROGRESS_VERSION,
        source: repertoire.path.to_string_lossy().into_owned(),
        color: color_name(repertoire.color).to_owned(),
        content: content_hash(repertoire.pgn),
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
    let Ok(file) = serde_json::from_value::<StoredFile>(value) else {
        return Decoded::Invalid;
    };
    let Some(color) = parse_color(&file.color) else {
        return Decoded::Invalid;
    };
    Decoded::Current {
        source: file.source,
        color,
        content: file.content,
        progress: file.progress,
    }
}

pub(super) fn is_progress_file_name(name: &str) -> bool {
    name.starts_with(FILE_PREFIX) && name.ends_with(FILE_SUFFIX)
}

pub(super) fn color_name(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Black => "black",
    }
}

fn parse_color(text: &str) -> Option<Color> {
    match text {
        "white" => Some(Color::White),
        "black" => Some(Color::Black),
        _ => None,
    }
}

fn hash_text(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut text = String::with_capacity(digest.len() * 2);
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}
