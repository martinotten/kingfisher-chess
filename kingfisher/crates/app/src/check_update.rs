//! Checks the configured GitHub repository for a newer release.

mod error;
mod parse_release;
mod port;

#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use error::UpdateError;
pub use parse_release::{Version, compare_versions};
pub use port::{UpdateHttp, UpdateRequest};

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

/// Default repository checked for updates.
pub const RELEASES_REPO: &str = "martinotten/kingfisher-chess";

/// Tag prefix of stable releases.
pub const STABLE_TAG_PREFIX: &str = "kingfisher-chess-v";

/// Tag prefix of preview releases.
pub const PREVIEW_TAG_PREFIX: &str = "gpui-v";

/// Release channel to check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateChannel {
    /// Stable releases tagged `kingfisher-chess-v*`.
    #[default]
    Stable,
    /// Preview releases tagged `gpui-v*`.
    Preview,
}

impl UpdateChannel {
    /// Returns the tag prefix of the channel.
    pub fn tag_prefix(self) -> &'static str {
        match self {
            Self::Stable => STABLE_TAG_PREFIX,
            Self::Preview => PREVIEW_TAG_PREFIX,
        }
    }
}

/// Result of comparing the newest release with the running version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// No newer release exists.
    UpToDate {
        /// Version that was checked.
        current: String,
    },
    /// A newer release is available.
    Available {
        /// Newer version, without its tag prefix.
        version: String,
        /// HTTPS link to the release page.
        release_url: String,
    },
    /// The channel has no published release yet.
    NoRelease,
}

/// What is known about newer releases since the program started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// Nobody asked yet.
    #[default]
    NotChecked,
    /// The answer has not come yet.
    Checking,
    /// The last answer.
    Checked(UpdateOutcome),
    /// Why there was no answer.
    Failed(UpdateError),
}

impl UpdateState {
    /// Takes in the answer to a check.
    pub fn from_answer(answer: Result<UpdateOutcome, UpdateError>) -> Self {
        match answer {
            Ok(outcome) => Self::Checked(outcome),
            Err(error) => Self::Failed(error),
        }
    }

    /// The page of a newer release.
    pub fn release_page(&self) -> Option<&str> {
        match self {
            Self::Checked(UpdateOutcome::Available { release_url, .. }) => Some(release_url),
            _ => None,
        }
    }
}

/// GitHub repository whose releases are checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    owner: String,
    name: String,
}

impl Repository {
    /// Creates a repository from a validated owner and name.
    pub fn new(owner: &str, name: &str) -> Result<Self, UpdateError> {
        if !valid_segment(owner) || !valid_segment(name) {
            return Err(UpdateError::InvalidRepository);
        }
        Ok(Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    /// Returns the Kingfisher repository.
    pub fn kingfisher() -> Self {
        let mut parts = RELEASES_REPO.split('/');
        Self {
            owner: parts.next().unwrap_or_default().to_owned(),
            name: parts.next().unwrap_or_default().to_owned(),
        }
    }

    /// Returns the page of the repository in the browser.
    pub fn home_page(&self) -> String {
        format!("https://github.com/{}/{}", self.owner, self.name)
    }

    /// Returns the GitHub releases API URL.
    pub fn releases_url(&self) -> String {
        format!(
            "https://api.github.com/repos/{}/{}/releases?per_page=30",
            self.owner, self.name
        )
    }

    /// Returns the base URL of release pages.
    pub fn release_base(&self) -> String {
        format!("{}/releases", self.home_page())
    }
}

impl Default for Repository {
    fn default() -> Self {
        Self::kingfisher()
    }
}

fn valid_segment(segment: &str) -> bool {
    if segment.is_empty() || segment.len() > 100 || matches!(segment, "." | "..") {
        return false;
    }
    segment
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

/// Update checker flow.
pub struct UpdateChecker {
    source: Arc<dyn UpdateHttp>,
    repository: Repository,
}

impl UpdateChecker {
    /// Creates a checker for the configured repository.
    pub fn new(source: Arc<dyn UpdateHttp>, repository: Repository) -> Self {
        Self { source, repository }
    }

    /// Returns the configured repository.
    pub fn repository(&self) -> &Repository {
        &self.repository
    }

    /// Checks the newest release on a channel against the current version.
    pub async fn check(
        &self,
        channel: UpdateChannel,
        current: &str,
        cancel: &Cancel,
    ) -> Result<UpdateOutcome, UpdateError> {
        let current_version =
            Version::parse(current).ok_or_else(|| UpdateError::InvalidVersion {
                version: current.to_owned(),
            })?;
        if cancel.is_cancelled() {
            return Err(UpdateError::Request(RequestError::Cancelled));
        }
        let request = UpdateRequest {
            url: self.repository.releases_url(),
        };
        let body = self.source.fetch(request, cancel.clone()).await?;
        let release = parse_release::extract_release(
            &body,
            channel.tag_prefix(),
            &self.repository.release_base(),
        )?;
        Ok(match release {
            None => UpdateOutcome::NoRelease,
            Some(release) if release.parsed > current_version => UpdateOutcome::Available {
                version: release.version,
                release_url: release.url,
            },
            Some(_) => UpdateOutcome::UpToDate {
                current: current.to_owned(),
            },
        })
    }
}
