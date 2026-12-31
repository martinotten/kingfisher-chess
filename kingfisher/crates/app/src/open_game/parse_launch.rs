//! What the program is asked to open: command line arguments, links and dropped files.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use url::Url;

use super::error::OpenGameError;

/// Scheme of the links that a browser hands to the program,
/// as in `kingfisher-chess://import?url=https%3A%2F%2Flichess.org%2Fabcdefgh`.
pub const LINK_SCHEME: &str = "kingfisher-chess";

/// What one start of the program asks for.
#[derive(Debug, Default)]
pub struct Launch {
    /// Local paths to open, in argument order.
    pub paths: Vec<PathBuf>,
    /// Addresses of games on the web, in argument order.
    pub links: Vec<String>,
    /// Arguments that were not usable local paths.
    pub errors: Vec<OpenGameError>,
}

/// Parses process arguments (without the program name) into local paths.
///
/// `--` forces all following arguments to be paths. Other dash-prefixed
/// options are ignored. `file:` URLs are decoded, links of the browser give the
/// address of a game, and other URLs are reported.
pub fn parse_command_line(args: &[OsString], cwd: &Path) -> Launch {
    parse_command_line_for(args, cwd, cfg!(windows))
}

/// Like [`parse_command_line`] with the target platform chosen explicitly.
pub fn parse_command_line_for(args: &[OsString], cwd: &Path, windows: bool) -> Launch {
    let mut parsed = Launch::default();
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
        if !options_done && text.contains("://") {
            parsed.push_url(&text, windows);
            continue;
        }
        parsed.push_path(path_from_argument(arg, cwd));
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

impl Launch {
    fn push_path(&mut self, path: Result<PathBuf, OpenGameError>) {
        match path {
            Ok(path) => self.paths.push(path),
            Err(error) => self.errors.push(error),
        }
    }

    fn push_url(&mut self, text: &str, windows: bool) {
        if text.to_ascii_lowercase().starts_with("file://") {
            self.push_path(parse_file_url_for(text, windows));
        } else if let Some(link) = parse_browser_link(text) {
            self.links.push(link);
        } else {
            self.errors
                .push(OpenGameError::UnsupportedUrl(text.to_owned()));
        }
    }
}

/// The web address inside a link of the browser.
fn parse_browser_link(text: &str) -> Option<String> {
    let link = Url::parse(text).ok()?;
    if link.scheme() != LINK_SCHEME || !link.host_str()?.eq_ignore_ascii_case("import") {
        return None;
    }
    let (_, address) = link.query_pairs().find(|(name, _)| name == "url")?;
    let web = Url::parse(&address).ok()?;
    matches!(web.scheme(), "http" | "https").then(|| address.into_owned())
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
