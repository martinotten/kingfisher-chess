//! Restoring tabs lazily and persisting them with debounce and backoff.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use kingfisher_domain::parse_pgn::parse_game;

use crate::arrange_tabs::{PendingGame, Tab, TabContent, TabId, TabIssue, TabTitle, Tabs};
use crate::edit_game::{EditedGame, GameOrigin};

use super::error::{RestoreNotice, RestoreSessionError, RestoredTabInfo, TabReport};
use super::port::{FileMeta, QuarantineReason, SessionFilePort};
use super::store_session::{
    ParsedSession, StoredContent, StoredFile, empty_file, normalize_file, parse_session,
};
use super::write_tabs::snapshot_bytes;

/// Default debounce for session writes.
pub const SESSION_DEBOUNCE_MS: u64 = 300;

const MAX_BACKOFF: Duration = Duration::from_secs(60);

struct Entry {
    content: StoredContent,
    issue: Option<TabIssue>,
    needs_hash: bool,
}

#[derive(Clone, Copy)]
enum MetaStatus {
    Matching,
    Missing,
    Changed,
    NeedsHash,
    Unreadable,
}

/// Restored tab reports, notice and the debounced writer.
pub struct RestoredSession {
    entries: Vec<Entry>,
    infos: Vec<RestoredTabInfo>,
    active: usize,
    notice: Option<RestoreNotice>,
    debounce: Duration,
    dirty: bool,
    due_at: Option<Duration>,
    retry_at: Option<Duration>,
    backoff: Duration,
    failure_reported: bool,
}

/// Restores the session with the default debounce interval.
///
/// # Errors
///
/// Returns [`RestoreSessionError`] when the session file cannot be read or a
/// file that must be moved aside cannot be renamed.
pub fn restore(port: &dyn SessionFilePort) -> Result<RestoredSession, RestoreSessionError> {
    restore_with_debounce(port, Duration::from_millis(SESSION_DEBOUNCE_MS))
}

/// Restores the session with an explicit debounce interval.
///
/// # Errors
///
/// Returns [`RestoreSessionError`] when the session file cannot be read or a
/// file that must be moved aside cannot be renamed.
pub fn restore_with_debounce(
    port: &dyn SessionFilePort,
    debounce: Duration,
) -> Result<RestoredSession, RestoreSessionError> {
    let (stored, notice) = load_file(port)?;
    let (entries, infos) = build_entries(stored.tabs, port);
    let active = stored.active.min(infos.len().saturating_sub(1));
    Ok(RestoredSession {
        entries,
        infos,
        active,
        notice,
        debounce,
        dirty: false,
        due_at: None,
        retry_at: None,
        backoff: debounce,
        failure_reported: false,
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

fn content_unsaved(content: &StoredContent) -> bool {
    match content {
        StoredContent::Start => false,
        StoredContent::Game { unsaved, .. } => *unsaved,
    }
}

fn title_for_content(content: &StoredContent) -> TabTitle {
    match content {
        StoredContent::Start => TabTitle::Start,
        StoredContent::Game { origin, .. } => TabTitle::for_origin(origin),
    }
}

fn meta_status(place: &crate::open_game::FilePlace, meta: Option<FileMeta>) -> MetaStatus {
    let Some(meta) = meta else {
        return MetaStatus::Missing;
    };
    if meta.len != place.stamp.len() {
        return MetaStatus::Changed;
    }
    if meta.modified_nanos == place.stamp.modified_nanos() {
        MetaStatus::Matching
    } else {
        MetaStatus::NeedsHash
    }
}

fn check_origin_meta(
    origin: &GameOrigin,
    cache: &mut HashMap<PathBuf, MetaStatus>,
    port: &dyn SessionFilePort,
) -> (Option<TabIssue>, bool) {
    let GameOrigin::File(place) = origin else {
        return (None, false);
    };
    let path = place.path.clone();
    let status = *cache
        .entry(path.clone())
        .or_insert_with(|| match port.file_meta(&path) {
            Ok(meta) => meta_status(place, meta),
            Err(_) => MetaStatus::Unreadable,
        });
    match status {
        MetaStatus::Matching => (None, false),
        MetaStatus::Missing => (Some(TabIssue::FileMissing { path }), false),
        MetaStatus::Changed => (Some(TabIssue::FileChanged { path }), false),
        MetaStatus::NeedsHash => (Some(TabIssue::FileChanged { path }), true),
        MetaStatus::Unreadable => (Some(TabIssue::FileUnreadable { path }), false),
    }
}

fn build_entries(
    tabs: Vec<StoredContent>,
    port: &dyn SessionFilePort,
) -> (Vec<Entry>, Vec<RestoredTabInfo>) {
    let mut cache: HashMap<PathBuf, MetaStatus> = HashMap::new();
    let mut entries = Vec::with_capacity(tabs.len());
    let mut infos = Vec::with_capacity(tabs.len());
    for (index, content) in tabs.into_iter().enumerate() {
        let (issue, needs_hash) = match &content {
            StoredContent::Start => (None, false),
            StoredContent::Game { origin, .. } => check_origin_meta(origin, &mut cache, port),
        };
        let title = title_for_content(&content);
        let unsaved = content_unsaved(&content) || issue.is_some();
        infos.push(RestoredTabInfo {
            index,
            title,
            start: matches!(content, StoredContent::Start),
            unsaved,
            issue: issue.clone(),
        });
        entries.push(Entry {
            content,
            issue,
            needs_hash,
        });
    }
    (entries, infos)
}

fn pending_from(content: StoredContent, issue: Option<TabIssue>, needs_hash: bool) -> TabContent {
    match content {
        StoredContent::Start => TabContent::Start,
        StoredContent::Game {
            pgn,
            origin,
            orientation,
            selected,
            unsaved,
        } => TabContent::Pending(PendingGame {
            pgn,
            origin,
            orientation,
            selected,
            unsaved,
            issue,
            needs_hash,
        }),
    }
}

pub(super) fn refresh_pending(pending: &mut PendingGame, port: &dyn SessionFilePort) {
    if !pending.needs_hash {
        return;
    }
    pending.needs_hash = false;
    if let GameOrigin::File(place) = &pending.origin {
        let path = place.path.clone();
        match port.file_stamp(&place.path) {
            Ok(Some(stamp)) if stamp.has_same_content(&place.stamp) => {
                pending.issue = None;
            }
            Ok(Some(_)) => pending.issue = Some(TabIssue::FileChanged { path }),
            Ok(None) => pending.issue = Some(TabIssue::FileMissing { path }),
            Err(_) => pending.issue = Some(TabIssue::FileUnreadable { path }),
        }
    }
}

impl RestoredSession {
    /// What the user should be told when opening the session file.
    pub const fn notice(&self) -> Option<&RestoreNotice> {
        self.notice.as_ref()
    }

    /// Number of restored tabs.
    pub fn tab_count(&self) -> usize {
        self.infos.len()
    }

    /// Metadata of every restored tab without parsing any game.
    pub fn tabs(&self) -> Vec<RestoredTabInfo> {
        self.infos.clone()
    }

    /// File problems reported per tab.
    pub fn reports(&self) -> Vec<TabReport> {
        self.infos
            .iter()
            .filter_map(|info| {
                info.issue.as_ref().map(|issue| TabReport {
                    index: info.index,
                    title: info.title.clone(),
                    issue: issue.clone(),
                })
            })
            .collect()
    }

    /// Builds the tabs into `tabs`, parsing only the active game.
    ///
    /// # Errors
    ///
    /// Returns a typed error if a tab cannot be installed or activated.
    pub fn install(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &mut Tabs,
    ) -> Result<Vec<TabId>, RestoreSessionError> {
        tabs.clear();
        let entries = std::mem::take(&mut self.entries);
        let mut ids = Vec::with_capacity(entries.len());
        for entry in entries {
            let content = pending_from(entry.content, entry.issue, entry.needs_hash);
            let id = tabs.open_new(content);
            ids.push(id);
        }
        if ids.is_empty() {
            let id = tabs.open_new(TabContent::Start);
            ids.push(id);
        }
        let active_index = self.active.min(ids.len().saturating_sub(1));
        if let Some(id) = ids.get(active_index).copied() {
            self.activate(port, tabs, id)?;
        }
        Ok(ids)
    }

    /// Activates `tab_id` and parses its game if it was still pending.
    ///
    /// # Errors
    ///
    /// Returns an error for unknown tabs or content replacement failures.
    pub fn activate(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &mut Tabs,
        tab_id: TabId,
    ) -> Result<(), RestoreSessionError> {
        tabs.activate(tab_id)?;
        let Some(pending) = tabs
            .tab(tab_id)
            .and_then(|tab: &Tab| tab.content().as_pending())
            .cloned()
        else {
            return Ok(());
        };
        let mut pending = pending;
        refresh_pending(&mut pending, port);
        let dirty = pending.unsaved || pending.issue.is_some();
        let tree = parse_game(&pending.pgn).tree;
        let mut game = EditedGame::from_restored(tree, pending.origin, dirty);
        game.set_orientation(pending.orientation);
        game.go_to_path(&pending.selected);
        tabs.replace_content(tab_id, TabContent::game(game))?;
        Ok(())
    }

    /// Materializes whichever tab the caller activated in `tabs`.
    ///
    /// # Errors
    ///
    /// Returns an error when materializing that tab fails.
    pub fn ensure_active(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &mut Tabs,
    ) -> Result<(), RestoreSessionError> {
        if let Some(id) = tabs.active() {
            self.activate(port, tabs, id)?;
        }
        Ok(())
    }

    /// Marks the session for a debounced write at `now`. The first change
    /// fixes the deadline; the snapshot is built only when the write is due.
    pub fn schedule_save(&mut self, now: Duration) {
        self.dirty = true;
        if self.due_at.is_none() {
            self.due_at = Some(now.saturating_add(self.debounce));
        }
    }

    /// Whether a write is still pending.
    pub const fn is_pending(&self) -> bool {
        self.dirty
    }

    /// Writes a snapshot of the current tabs once the deadline passed.
    /// Returns whether a write happened. Failed writes back off and are
    /// reported only once until a later write succeeds.
    ///
    /// # Errors
    ///
    /// Returns the port's write error on the first failure of a streak.
    pub fn write_due(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &Tabs,
        now: Duration,
    ) -> Result<bool, RestoreSessionError> {
        if !self.dirty {
            return Ok(false);
        }
        if let Some(retry_at) = self.retry_at {
            if now < retry_at {
                return Ok(false);
            }
        } else if let Some(due) = self.due_at
            && now < due
        {
            return Ok(false);
        }
        let bytes = snapshot_bytes(tabs);
        match port.write_session(&bytes) {
            Ok(()) => {
                self.dirty = false;
                self.due_at = None;
                self.retry_at = None;
                self.backoff = self.debounce;
                self.failure_reported = false;
                Ok(true)
            }
            Err(error) => {
                let report = !self.failure_reported;
                self.failure_reported = true;
                self.retry_at = Some(now.saturating_add(self.backoff));
                self.backoff = self.backoff.saturating_mul(2).min(MAX_BACKOFF);
                if report { Err(error) } else { Ok(false) }
            }
        }
    }

    /// Writes the current tabs immediately, for quitting the app.
    ///
    /// # Errors
    ///
    /// Returns a port error when the write fails.
    pub fn flush(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &Tabs,
    ) -> Result<(), RestoreSessionError> {
        let bytes = snapshot_bytes(tabs);
        port.write_session(&bytes)?;
        self.dirty = false;
        self.due_at = None;
        self.retry_at = None;
        self.backoff = self.debounce;
        self.failure_reported = false;
        Ok(())
    }
}
