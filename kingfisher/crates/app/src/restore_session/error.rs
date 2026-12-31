//! Failures, notices and per-tab reports when restoring a session.

use std::io;
use std::path::PathBuf;

use crate::arrange_tabs::{ArrangeTabsError, TabTitle};
use crate::locate_game::TabIssue;

/// The current session file format version.
pub const SESSION_VERSION: u64 = 1;

/// A failure that prevented reading, moving aside or writing the session.
#[derive(Debug, thiserror::Error)]
pub enum RestoreSessionError {
    /// The session file could not be read or written.
    #[error("the session file could not be accessed: {source}")]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying file system error.
        #[source]
        source: io::Error,
    },
    /// A session file that had to be moved aside could not be renamed.
    #[error("the session file could not be moved aside: {source}")]
    Backup {
        /// Session path that could not be renamed.
        path: PathBuf,
        /// Underlying file system error.
        #[source]
        source: io::Error,
    },
    /// A tab operation failed while installing or activating restored tabs.
    #[error(transparent)]
    Tabs(#[from] ArrangeTabsError),
    /// The session could not be encoded as JSON.
    #[error("the session could not be encoded: {source}")]
    Encode {
        /// Underlying JSON encoding error.
        #[source]
        source: serde_json::Error,
    },
}

/// Something the user should be told when opening the session file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreNotice {
    /// The session file could not be read and was renamed to this backup.
    Unreadable {
        /// Path of the renamed backup file.
        backup: PathBuf,
    },
    /// The session file was written by a newer version, moved aside and
    /// replaced by this run's session.
    NewerVersion {
        /// Version number found in the file.
        version: u64,
        /// Path of the renamed backup file.
        backup: PathBuf,
    },
}

/// Metadata of one restored tab before its game is parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoredTabInfo {
    /// Zero-based position in the restored order.
    pub index: usize,
    /// Language-free title derived from the tab content.
    pub title: TabTitle,
    /// Whether this is an empty start tab.
    pub start: bool,
    /// Whether the tab has unsaved content that a close decision protects.
    pub unsaved: bool,
    /// File problem found while checking the tab, if any.
    pub issue: Option<TabIssue>,
}

/// A per-tab report shown after restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabReport {
    /// Zero-based position in the restored order.
    pub index: usize,
    /// Language-free title derived from the tab content.
    pub title: TabTitle,
    /// Problem found with the tab's file.
    pub issue: TabIssue,
}
