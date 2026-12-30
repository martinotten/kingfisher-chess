//! Restoring a stored session into plain values without scheduling writes.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::arrange_tabs::{PendingGame, TabContent, TabId, TabIssue, TabTitle, Tabs};
use crate::edit_game::GameOrigin;

use super::error::{RestoreNotice, RestoreSessionError, RestoredTabInfo, TabReport};
use super::port::{FileMeta, QuarantineReason, SessionFilePort};
use super::store_session::{
    ParsedSession, StoredContent, StoredFile, empty_file, normalize_file, parse_session,
};

#[derive(Clone, Copy)]
enum MetaStatus {
    Matching,
    Missing,
    Changed,
    NotChecked,
    Unreadable,
}

enum RestoredTab {
    Start,
    Pending(Box<PendingGame>),
}

/// Tabs read from the stored session, with the notice and reports they carry.
pub struct RestoredTabs {
    tabs: Vec<RestoredTab>,
    active: usize,
    notice: Option<RestoreNotice>,
}

/// Restores the stored session and checks game file metadata without hashing.
///
/// # Errors
///
/// Returns [`RestoreSessionError`] when the session file cannot be read or a
/// file that must be moved aside cannot be renamed.
pub fn restore(port: &dyn SessionFilePort) -> Result<RestoredTabs, RestoreSessionError> {
    let (stored, notice) = load_file(port)?;
    let mut tabs = build_tabs(stored.tabs, port);
    if tabs.is_empty() {
        tabs.push(RestoredTab::Start);
    }
    let active = stored.active.min(tabs.len().saturating_sub(1));
    Ok(RestoredTabs {
        tabs,
        active,
        notice,
    })
}

fn load_file(
    port: &dyn SessionFilePort,
) -> Result<(StoredFile, Option<RestoreNotice>), RestoreSessionError> {
    let Some(bytes) = port.read_session()? else {
        return Ok((empty_file(), None));
    };
    match parse_session(&bytes) {
        ParsedSession::Valid(file) => Ok((normalize_file(file), None)),
        ParsedSession::Newer(version) => {
            let backup = port.quarantine_session(QuarantineReason::NewerVersion { version })?;
            Ok((
                empty_file(),
                Some(RestoreNotice::NewerVersion { version, backup }),
            ))
        }
        ParsedSession::Unreadable => {
            let backup = port.quarantine_session(QuarantineReason::Unreadable)?;
            Ok((empty_file(), Some(RestoreNotice::Unreadable { backup })))
        }
    }
}

fn meta_status(place: &crate::locate_game::FilePlace, meta: Option<FileMeta>) -> MetaStatus {
    let Some(meta) = meta else {
        return MetaStatus::Missing;
    };
    if meta.len != place.stamp.len() {
        return MetaStatus::Changed;
    }
    if meta.modified_nanos == place.stamp.modified_nanos() {
        MetaStatus::Matching
    } else {
        MetaStatus::NotChecked
    }
}

fn check_origin_meta(
    origin: &GameOrigin,
    cache: &mut HashMap<PathBuf, Result<Option<FileMeta>, ()>>,
    port: &dyn SessionFilePort,
) -> (Option<TabIssue>, bool) {
    let GameOrigin::File(place) = origin else {
        return (None, false);
    };
    let path = place.path.clone();
    let meta = *cache
        .entry(path.clone())
        .or_insert_with(|| port.file_meta(&path).map_err(|_| ()));
    let status = match meta {
        Ok(meta) => meta_status(place, meta),
        Err(()) => MetaStatus::Unreadable,
    };
    match status {
        MetaStatus::Matching => (None, false),
        MetaStatus::Missing => (Some(TabIssue::FileMissing { path }), false),
        MetaStatus::Changed => (Some(TabIssue::FileChanged { path }), false),
        MetaStatus::NotChecked => (None, true),
        MetaStatus::Unreadable => (Some(TabIssue::FileUnreadable { path }), false),
    }
}

fn build_tabs(tabs: Vec<StoredContent>, port: &dyn SessionFilePort) -> Vec<RestoredTab> {
    let mut cache: HashMap<PathBuf, Result<Option<FileMeta>, ()>> = HashMap::new();
    tabs.into_iter()
        .map(|content| match content {
            StoredContent::Start => RestoredTab::Start,
            StoredContent::Game {
                pgn,
                origin,
                orientation,
                selected,
                unsaved,
            } => {
                let (issue, needs_hash) = check_origin_meta(&origin, &mut cache, port);
                RestoredTab::Pending(Box::new(PendingGame {
                    pgn,
                    origin,
                    orientation,
                    selected,
                    unsaved,
                    issue,
                    needs_hash,
                }))
            }
        })
        .collect()
}

fn title_for(tab: &RestoredTab) -> TabTitle {
    match tab {
        RestoredTab::Start => TabTitle::Start,
        RestoredTab::Pending(pending) => TabTitle::for_origin(&pending.origin),
    }
}

impl RestoredTabs {
    /// What the user should be told when opening the session file.
    pub fn notice(&self) -> Option<&RestoreNotice> {
        self.notice.as_ref()
    }

    /// Number of restored tabs.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// Metadata of every restored tab without parsing any game.
    pub fn tabs(&self) -> Vec<RestoredTabInfo> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| match tab {
                RestoredTab::Start => RestoredTabInfo {
                    index,
                    title: TabTitle::Start,
                    start: true,
                    unsaved: false,
                    issue: None,
                },
                RestoredTab::Pending(pending) => RestoredTabInfo {
                    index,
                    title: title_for(tab),
                    start: false,
                    unsaved: pending.unsaved,
                    issue: pending.issue.clone(),
                },
            })
            .collect()
    }

    /// File problems reported per tab.
    pub fn reports(&self) -> Vec<TabReport> {
        self.tabs
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| {
                let RestoredTab::Pending(pending) = tab else {
                    return None;
                };
                let issue = pending.issue.as_ref()?;
                Some(TabReport {
                    index,
                    title: title_for(tab),
                    issue: issue.clone(),
                })
            })
            .collect()
    }

    /// Installs the restored tabs lazily into `tabs` without parsing a game.
    ///
    /// # Errors
    ///
    /// Returns a typed error if the restored active tab cannot be selected.
    pub fn install(self, tabs: &mut Tabs) -> Result<Vec<TabId>, RestoreSessionError> {
        tabs.clear();
        let mut ids = Vec::with_capacity(self.tabs.len());
        for tab in self.tabs {
            let content = match tab {
                RestoredTab::Start => TabContent::Start,
                RestoredTab::Pending(pending) => TabContent::pending(*pending),
            };
            ids.push(tabs.open_new(content));
        }
        if ids.is_empty() {
            ids.push(tabs.open_new(TabContent::Start));
        }
        let active = self.active.min(ids.len().saturating_sub(1));
        if let Some(id) = ids.get(active).copied() {
            tabs.activate(id)?;
        }
        Ok(ids)
    }
}
