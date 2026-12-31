//! Restoring a stored session into plain values without scheduling writes.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::arrange_tabs::{ActivityKind, PendingGame, TabContent, TabId, TabTitle, Tabs};
use crate::edit_game::GameOrigin;
use crate::locate_game::TabIssue;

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

struct RestoredTab {
    content: RestoredContent,
    name: Option<String>,
}

enum RestoredContent {
    Start,
    Pending(Box<PendingGame>),
    Activity(ActivityKind),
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
    let (tabs, active) = build_tabs(stored, port);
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
) -> Option<TabIssue> {
    let GameOrigin::File(place) = origin else {
        return None;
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
        MetaStatus::Matching | MetaStatus::NotChecked => None,
        MetaStatus::Missing => Some(TabIssue::FileMissing { path }),
        MetaStatus::Changed => Some(TabIssue::FileChanged { path }),
        MetaStatus::Unreadable => Some(TabIssue::FileUnreadable { path }),
    }
}

fn restore_content(
    content: StoredContent,
    cache: &mut HashMap<PathBuf, Result<Option<FileMeta>, ()>>,
    port: &dyn SessionFilePort,
) -> Option<RestoredContent> {
    match content {
        StoredContent::Start => Some(RestoredContent::Start),
        StoredContent::Game {
            pgn,
            origin,
            orientation,
            selected,
            unsaved,
        } => {
            let issue = check_origin_meta(&origin, cache, port);
            Some(RestoredContent::Pending(Box::new(PendingGame {
                pgn,
                origin,
                orientation,
                selected,
                unsaved,
                select_end: false,
                issue,
            })))
        }
        StoredContent::Activity {
            kind,
            pgn,
            orientation,
        } => match pgn {
            Some(pgn) => Some(RestoredContent::Pending(Box::new(PendingGame {
                pgn,
                origin: GameOrigin::New,
                orientation,
                selected: Vec::new(),
                unsaved: true,
                select_end: true,
                issue: None,
            }))),
            None => ActivityKind::from_key(&kind).map(RestoredContent::Activity),
        },
    }
}

fn build_tabs(stored: StoredFile, port: &dyn SessionFilePort) -> (Vec<RestoredTab>, usize) {
    let mut cache: HashMap<PathBuf, Result<Option<FileMeta>, ()>> = HashMap::new();
    let active_index = stored.active;
    let mut names = stored.names.into_iter();
    let mut restored = Vec::new();
    let mut active = 0usize;
    let mut active_kept = false;
    for (index, content) in stored.tabs.into_iter().enumerate() {
        let name = names.next().flatten();
        if let Some(content) = restore_content(content, &mut cache, port) {
            if index == active_index {
                active = restored.len();
                active_kept = true;
            }
            restored.push(RestoredTab { content, name });
        }
    }
    if restored.is_empty() {
        restored.push(RestoredTab {
            content: RestoredContent::Start,
            name: None,
        });
    }
    if !active_kept {
        active = active_index.min(restored.len().saturating_sub(1));
    }
    (restored, active)
}

fn title_for(tab: &RestoredTab) -> TabTitle {
    if let Some(name) = &tab.name {
        return TabTitle::Named(name.clone());
    }
    match &tab.content {
        RestoredContent::Start => TabTitle::Start,
        RestoredContent::Pending(pending) => pending.title(),
        RestoredContent::Activity(kind) => TabTitle::Activity(*kind),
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
            .map(|(index, tab)| match &tab.content {
                RestoredContent::Start => RestoredTabInfo {
                    index,
                    title: title_for(tab),
                    start: true,
                    unsaved: false,
                    issue: None,
                },
                RestoredContent::Pending(pending) => RestoredTabInfo {
                    index,
                    title: title_for(tab),
                    start: false,
                    unsaved: pending.unsaved,
                    issue: pending.issue.clone(),
                },
                RestoredContent::Activity(_) => RestoredTabInfo {
                    index,
                    title: title_for(tab),
                    start: false,
                    unsaved: false,
                    issue: None,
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
                let RestoredContent::Pending(pending) = &tab.content else {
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
            let content = match tab.content {
                RestoredContent::Start => TabContent::Start,
                RestoredContent::Pending(pending) => TabContent::pending(*pending),
                RestoredContent::Activity(kind) => TabContent::Activity(kind),
            };
            let id = tabs.open_new(content);
            tabs.rename(id, tab.name.as_deref().unwrap_or_default());
            ids.push(id);
        }
        if let Some(id) = ids.get(self.active).copied() {
            tabs.activate(id)?;
        }
        Ok(ids)
    }
}
