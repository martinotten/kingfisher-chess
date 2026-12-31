//! File and folder name rules that hold on every supported platform.

/// Longest name in bytes. Common filesystems allow 255, and the longest thing
/// added to a name is ".duckdb.wal".
pub const MAX_NAME_BYTES: usize = 240;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const INVALID_CHARS: [char; 9] = ['<', '>', ':', '"', '|', '?', '*', '/', '\\'];

/// Why a name cannot be used for a file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameProblem {
    /// The name is empty after trimming.
    Empty,
    /// The name is longer than [`MAX_NAME_BYTES`].
    TooLong,
    /// The name contains forbidden punctuation, controls or a reserved device name.
    Invalid,
}

/// Trims and validates a single file or folder name.
pub fn validate(name: &str) -> Result<String, NameProblem> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(NameProblem::Empty);
    }
    if trimmed.len() > MAX_NAME_BYTES {
        return Err(NameProblem::TooLong);
    }
    if trimmed.ends_with('.')
        || trimmed
            .chars()
            .any(|character| character.is_control() || INVALID_CHARS.contains(&character))
    {
        return Err(NameProblem::Invalid);
    }
    let first = trimmed.split('.').next().unwrap_or_default();
    if RESERVED.contains(&first.to_uppercase().as_str()) {
        return Err(NameProblem::Invalid);
    }
    Ok(trimmed.to_owned())
}

/// Trims a name, removes one optional `extension` suffix and validates the stem.
pub fn validate_stem(name: &str, extension: &str) -> Result<String, NameProblem> {
    let trimmed = name.trim();
    let stem = trimmed
        .strip_suffix(extension)
        .or_else(|| strip_suffix_ignoring_ascii_case(trimmed, extension))
        .unwrap_or(trimmed);
    validate(stem.trim())
}

fn strip_suffix_ignoring_ascii_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let split = text.len().checked_sub(suffix.len())?;
    let tail = text.get(split..)?;
    tail.eq_ignore_ascii_case(suffix)
        .then_some(text.get(..split))
        .flatten()
}

/// Suggests a valid file stem from a database title.
///
/// Runs of punctuation or spaces become one hyphen; the result is lowercase,
/// bounded to [`MAX_NAME_BYTES`] and never a reserved device name.
pub fn suggest_stem(title: &str) -> String {
    let mut stem = String::new();
    for character in title.trim().chars() {
        if character.is_alphanumeric() {
            for lower in character.to_lowercase() {
                stem.push(lower);
            }
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
    }
    trim_hyphens(&mut stem);
    let stem = truncate_stem(&stem, MAX_NAME_BYTES);
    if stem.is_empty() {
        return "database".to_owned();
    }
    if validate(&stem).is_ok() {
        return stem;
    }
    let suffix = "-database";
    let base = truncate_stem(&stem, MAX_NAME_BYTES.saturating_sub(suffix.len()));
    if base.is_empty() {
        "database".to_owned()
    } else {
        format!("{base}{suffix}")
    }
}

fn trim_hyphens(value: &mut String) {
    while value.ends_with('-') {
        value.pop();
    }
}

fn truncate_stem(value: &str, limit: usize) -> String {
    let mut end = value.len().min(limit);
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    let mut truncated = value.get(..end).unwrap_or_default().to_owned();
    trim_hyphens(&mut truncated);
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_checked_for_length_and_punctuation() {
        assert_eq!(validate("  study "), Ok("study".into()));
        assert_eq!(validate("   "), Err(NameProblem::Empty));
        assert_eq!(validate("."), Err(NameProblem::Invalid));
        assert_eq!(validate("a/b"), Err(NameProblem::Invalid));
        assert_eq!(validate("a\tb"), Err(NameProblem::Invalid));
        let too_long = "x".repeat(MAX_NAME_BYTES + 1);
        assert_eq!(validate(&too_long), Err(NameProblem::TooLong));
        assert_eq!(
            validate(&"x".repeat(MAX_NAME_BYTES)).map(|s| s.len()),
            Ok(MAX_NAME_BYTES)
        );
    }

    #[test]
    fn reserved_device_names_are_rejected_with_and_without_extension() {
        for reserved in ["CON", "con", "nul.pgn", "CON.txt", "lpt9.duckdb"] {
            assert_eq!(validate(reserved), Err(NameProblem::Invalid), "{reserved}");
        }
        for allowed in ["COM0", "COM10", "LPT10", "CONSOLE", "nul_file"] {
            assert_eq!(validate(allowed), Ok(allowed.to_owned()), "{allowed}");
        }
    }

    #[test]
    fn stems_strip_one_case_insensitive_suffix() {
        assert_eq!(validate_stem(" study.PGN ", ".pgn"), Ok("study".into()));
        assert_eq!(validate_stem("study.pgnx", ".pgn"), Ok("study.pgnx".into()));
        assert_eq!(validate_stem(".pgn", ".pgn"), Err(NameProblem::Empty));
        assert_eq!(
            validate_stem("openings.DUCKDB", ".duckdb"),
            Ok("openings".into())
        );
    }

    #[test]
    fn suggestions_are_safe_lowercase_stems() {
        assert_eq!(suggest_stem("Meine Partien"), "meine-partien");
        assert_eq!(suggest_stem("  Réti -- Opening!! "), "réti-opening");
        assert_eq!(suggest_stem(""), "database");
        assert_eq!(suggest_stem("!!!"), "database");
        assert_eq!(suggest_stem("CON"), "con-database");
        let long = suggest_stem(&"Titel ".repeat(80));
        assert!(long.len() <= MAX_NAME_BYTES);
        assert!(validate(&long).is_ok());
        assert!(suggest_stem("CON").ends_with("-database"));
    }
}
