//! Name and content rules that hold on every supported platform.

use super::FileKind;
use super::error::BrowseError;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
const INVALID_CHARS: [char; 9] = ['<', '>', ':', '"', '|', '?', '*', '/', '\\'];

const DEFAULT_PGN: &str = "[Event \"?\"]\n[Site \"?\"]\n[Date \"????.??.??\"]\n[Round \"?\"]\n[White \"?\"]\n[Black \"?\"]\n[Result \"*\"]\n\n*";

pub(super) fn validate(name: &str) -> Result<String, BrowseError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(BrowseError::EmptyName);
    }
    if trimmed.ends_with('.') || trimmed.ends_with(' ') {
        return Err(BrowseError::InvalidName);
    }
    if trimmed
        .chars()
        .any(|character| character.is_control() || INVALID_CHARS.contains(&character))
    {
        return Err(BrowseError::InvalidName);
    }
    let stem = trimmed.split('.').next().unwrap_or_default();
    let upper = stem.to_uppercase();
    if RESERVED.contains(&upper.as_str()) {
        return Err(BrowseError::InvalidName);
    }
    Ok(trimmed.to_owned())
}

pub(super) fn stem(name: &str) -> Result<String, BrowseError> {
    let trimmed = name.trim();
    let without_suffix = match trimmed.len().checked_sub(4) {
        Some(length)
            if trimmed
                .get(length..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".pgn")) =>
        {
            trimmed.get(..length).unwrap_or(trimmed)
        }
        _ => trimmed,
    };
    validate(without_suffix.trim())
}

pub(super) fn kind(kind: FileKind) -> Result<(), BrowseError> {
    if kind == FileKind::Folder {
        Err(BrowseError::InvalidKind)
    } else {
        Ok(())
    }
}

pub(super) fn contents(requested: Option<&str>) -> String {
    requested
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(DEFAULT_PGN)
        .to_owned()
}
