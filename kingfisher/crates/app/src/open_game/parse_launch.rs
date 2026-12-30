//! Local file paths from command line arguments, drag-and-drop and file URLs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::error::OpenGameError;

/// Result of parsing command line arguments.
#[derive(Debug, Default)]
pub struct CommandLine {
    /// Local paths to open, in argument order.
    pub paths: Vec<PathBuf>,
    /// Arguments that were not usable local paths.
    pub errors: Vec<OpenGameError>,
}

/// Parses process arguments (without the program name) into local paths.
///
/// `--` forces all following arguments to be paths. Other dash-prefixed
/// options are ignored. `file:` URLs are decoded; other URLs are reported.
pub fn parse_command_line(args: &[OsString], cwd: &Path) -> CommandLine {
    parse_command_line_for(args, cwd, cfg!(windows))
}

/// Like [`parse_command_line`] with the target platform chosen explicitly.
pub fn parse_command_line_for(args: &[OsString], cwd: &Path, windows: bool) -> CommandLine {
    let mut parsed = CommandLine::default();
    let mut options_done = false;
    for arg in args {
        if !options_done && arg == "--" {
            options_done = true;
            continue;
        }
        let text = arg.to_string_lossy();
        if !options_done && text.starts_with('-') {
            continue;
        }
        if !options_done && let Some(url_result) = parse_url_argument(&text, windows) {
            push_result(&mut parsed, url_result);
            continue;
        }
        push_result(&mut parsed, path_from_argument(arg, cwd));
    }
    parsed
}

/// Keeps only `.pgn` paths (case-insensitive) from a list of dropped paths.
pub fn filter_dropped(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pgn"))
        })
        .collect()
}

/// Removes the Windows verbatim prefix from a canonical path for display and
/// storage. Non-Windows platforms keep the path unchanged.
pub fn clean_canonical_path(path: &Path, windows: bool) -> PathBuf {
    if !windows {
        return path.to_path_buf();
    }
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

/// Decodes a `file://` URL for the chosen platform.
///
/// On Windows drive paths lose their leading slash and UNC URLs become
/// `//host/share` paths; on other platforms remote hosts are refused.
///
/// # Errors
///
/// Returns typed errors for remote hosts on non-Windows, malformed escapes and
/// non-UTF-8 escapes.
pub fn parse_file_url_for(url: &str, windows: bool) -> Result<PathBuf, OpenGameError> {
    let lower = url.to_ascii_lowercase();
    if !lower.starts_with("file://") {
        return Err(OpenGameError::UnsupportedUrl(url.to_owned()));
    }
    let rest = url.get("file://".len()..).unwrap_or("");
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, raw_path) = match rest.strip_prefix('/') {
        Some(path) => ("", format!("/{path}")),
        None => match rest.split_once('/') {
            Some((host, path)) => (host, format!("/{path}")),
            None => (rest, "/".to_owned()),
        },
    };
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        if !windows {
            return Err(OpenGameError::UnsupportedUrl(url.to_owned()));
        }
        let decoded = percent_decode(&raw_path)?;
        return Ok(PathBuf::from(format!("//{host}{decoded}")));
    }
    let decoded = percent_decode(&raw_path)?;
    if windows {
        Ok(PathBuf::from(strip_drive_slash(decoded)))
    } else {
        Ok(PathBuf::from(decoded))
    }
}

fn strip_drive_slash(path: String) -> String {
    let Some(rest) = path.strip_prefix('/') else {
        return path;
    };
    let mut chars = rest.chars();
    let drive = chars.next();
    let colon = chars.next();
    let after = chars.next();
    if drive.is_some_and(|ch| ch.is_ascii_alphabetic())
        && colon == Some(':')
        && after.is_none_or(|ch| ch == '/')
    {
        rest.to_owned()
    } else {
        path
    }
}

fn push_result(parsed: &mut CommandLine, result: Result<PathBuf, OpenGameError>) {
    match result {
        Ok(path) => parsed.paths.push(path),
        Err(error) => parsed.errors.push(error),
    }
}

fn parse_url_argument(text: &str, windows: bool) -> Option<Result<PathBuf, OpenGameError>> {
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("file://") {
        return Some(parse_file_url_for(text, windows));
    }
    if text.contains("://") {
        return Some(Err(OpenGameError::UnsupportedUrl(text.to_owned())));
    }
    None
}

fn percent_decode(text: &str) -> Result<String, OpenGameError> {
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while let Some(byte) = bytes.get(index) {
        if *byte == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value);
            let low = bytes.get(index + 2).copied().and_then(hex_value);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(invalid_url(text));
            };
            output.push((high << 4) | low);
            index += 3;
        } else {
            output.push(*byte);
            index += 1;
        }
    }
    String::from_utf8(output).map_err(|_| invalid_url(text))
}

fn invalid_url(text: &str) -> OpenGameError {
    OpenGameError::InvalidPath(format!("invalid escaped file URL: {text}"))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn path_from_argument(arg: &OsString, cwd: &Path) -> Result<PathBuf, OpenGameError> {
    let text = arg.to_string_lossy();
    if text.is_empty() || text.contains('\0') {
        return Err(OpenGameError::InvalidPath(text.into_owned()));
    }
    let path = PathBuf::from(arg);
    if path.is_absolute() || cwd.as_os_str().is_empty() {
        Ok(path)
    } else {
        Ok(cwd.join(path))
    }
}
