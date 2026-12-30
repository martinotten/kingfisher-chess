//! Semantic version comparison and GitHub release parsing.

use std::cmp::Ordering;

use serde_json::Value;

use super::error::UpdateError;

/// A semantic version with ignored build metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Option<Vec<String>>,
}

impl Version {
    /// Parses a semantic version, accepting a leading `v` and ignoring build
    /// metadata after `+`.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let without_build = trimmed.split('+').next()?;
        let (core, prerelease) = split_prerelease(without_build)?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let prerelease = match prerelease {
            Some(text) => Some(parse_identifiers(text)?),
            None => None,
        };
        Some(Self {
            major,
            minor,
            patch,
            prerelease,
        })
    }

    /// Compares two versions using semantic version precedence.
    pub fn compare(&self, other: &Self) -> Ordering {
        let core =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core != Ordering::Equal {
            return core;
        }
        compare_prerelease(self.prerelease.as_deref(), other.prerelease.as_deref())
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.compare(other)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compares two version strings, returning `None` when either is invalid.
pub fn compare_versions(candidate: &str, current: &str) -> Option<Ordering> {
    Some(Version::parse(candidate)?.cmp(&Version::parse(current)?))
}

fn split_prerelease(text: &str) -> Option<(&str, Option<&str>)> {
    match text.split_once('-') {
        Some((_, "")) => None,
        Some((core, pre)) => Some((core, Some(pre))),
        None => Some((text, None)),
    }
}

fn parse_identifiers(text: &str) -> Option<Vec<String>> {
    let identifiers: Vec<String> = text.split('.').map(str::to_owned).collect();
    if identifiers.iter().any(String::is_empty) {
        return None;
    }
    Some(identifiers)
}

fn compare_prerelease(left: Option<&[String]>, right: Option<&[String]>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(left), Some(right)) => compare_identifiers(left, right),
    }
}

fn compare_identifiers(left: &[String], right: &[String]) -> Ordering {
    for (a, b) in left.iter().zip(right.iter()) {
        let order = compare_identifier(a, b);
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

fn compare_identifier(left: &str, right: &str) -> Ordering {
    match (left.parse::<u64>(), right.parse::<u64>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => left.cmp(right),
    }
}

pub(crate) struct Release {
    pub(crate) parsed: Version,
    pub(crate) version: String,
    pub(crate) url: String,
}

pub(crate) fn extract_release(
    body: &[u8],
    prefix: &str,
    release_base: &str,
) -> Result<Option<Release>, UpdateError> {
    let value: Value =
        serde_json::from_slice(body).map_err(|error| UpdateError::InvalidResponse {
            message: error.to_string(),
        })?;
    let Value::Array(items) = value else {
        return Err(UpdateError::InvalidResponse {
            message: "release response was not a list".to_owned(),
        });
    };
    let mut best: Option<Release> = None;
    for item in &items {
        let Some(release) = release_candidate(item, prefix, release_base) else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|current| release.parsed > current.parsed)
        {
            best = Some(release);
        }
    }
    Ok(best)
}

fn belongs_to_repository(raw: &str, release_base: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    let Ok(base) = url::Url::parse(release_base) else {
        return false;
    };
    let base_path = format!("{}/", base.path().trim_end_matches('/'));
    url.scheme() == base.scheme()
        && url.host_str() == base.host_str()
        && url.port_or_known_default() == base.port_or_known_default()
        && url.path().starts_with(&base_path)
}

fn release_candidate(item: &Value, prefix: &str, release_base: &str) -> Option<Release> {
    if item.get("draft").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let tag = item.get("tag_name").and_then(Value::as_str)?;
    let version = tag.strip_prefix(prefix)?;
    let parsed = Version::parse(version)?;
    let url = item
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|url| belongs_to_repository(url, release_base))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{release_base}/tag/{tag}"));
    Some(Release {
        parsed,
        version: version.to_owned(),
        url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_links_must_belong_to_the_configured_repository() {
        let base = "https://github.com/acme/app/releases";
        assert!(belongs_to_repository(
            "https://github.com/acme/app/releases/tag/kingfisher-chess-v1",
            base
        ));
        assert!(belongs_to_repository(
            "https://github.com/acme/app/releases/tag/other",
            "https://github.com/acme/app/releases/"
        ));
        assert!(!belongs_to_repository(
            "http://github.com/acme/app/releases/tag/x",
            base
        ));
        assert!(!belongs_to_repository(
            "https://github.com.evil.test/acme/app/releases/tag/x",
            base
        ));
        assert!(!belongs_to_repository(
            "https://github.com:8443/acme/app/releases/tag/x",
            base
        ));
        assert!(!belongs_to_repository(
            "https://github.com/other/app/releases/tag/x",
            base
        ));
        assert!(!belongs_to_repository("not a url", base));
        assert!(!belongs_to_repository(
            "https://github.com/acme/app/releases/tag/x",
            "not a base"
        ));
    }

    #[test]
    fn duplicate_releases_keep_the_first_candidate() {
        let body = br#"[
            {"tag_name":"kingfisher-chess-v1.0.0","draft":false,"html_url":"https://github.com/acme/app/releases/tag/first"},
            {"tag_name":"kingfisher-chess-v1.0.0","draft":false,"html_url":"https://github.com/acme/app/releases/tag/second"}
        ]"#;
        let release = extract_release(
            body,
            "kingfisher-chess-v",
            "https://github.com/acme/app/releases",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            release.url,
            "https://github.com/acme/app/releases/tag/first"
        );
    }
}
