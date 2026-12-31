//! Grouped per-window state: saving, active tab, dialogs and recent files.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use gpui::Entity;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::open_game::{RECENT_LIMIT, RecentEntry, RecentFiles};
use kingfisher_app::save_game::{AutoSave, AutoSaveSetting, SaveRequest};

use super::analyse_tab::ActiveAnalysis;
use super::{PendingClose, SaveContinuation};
use crate::edit_game::{EditGameView, GameSnapshot};

pub(super) struct ActivePanel {
    pub(super) view: Option<(TabId, Entity<EditGameView>)>,
    pub(super) slot: Option<Rc<std::cell::RefCell<Option<GameSnapshot>>>>,
    pub(super) analysis: Option<ActiveAnalysis>,
    closing: Vec<Shared<BoxFuture<'static, ()>>>,
}

impl ActivePanel {
    pub(super) fn new() -> Self {
        Self {
            view: None,
            slot: None,
            analysis: None,
            closing: Vec::new(),
        }
    }

    pub(super) fn clear(&mut self) -> Option<ActiveAnalysis> {
        self.view = None;
        self.slot = None;
        self.analysis.take()
    }

    pub(super) fn clear_for(&mut self, tab_id: TabId) -> Option<ActiveAnalysis> {
        if self.view.as_ref().is_some_and(|(id, _)| *id == tab_id) {
            self.clear()
        } else {
            None
        }
    }

    pub(super) fn remember_closing(&mut self, stopped: BoxFuture<'static, ()>) {
        self.prune_closing();
        self.closing.push(stopped.shared());
    }

    pub(super) fn take_closing(&mut self) -> Option<BoxFuture<'static, ()>> {
        self.prune_closing();
        let pending = self.closing.clone();
        if pending.is_empty() {
            return None;
        }
        Some(Box::pin(async move {
            for stopped in pending {
                stopped.await;
            }
        }))
    }

    fn prune_closing(&mut self) {
        self.closing
            .retain(|stopped| stopped.clone().now_or_never().is_none());
    }

    pub(super) fn view_id(&self) -> Option<TabId> {
        self.view.as_ref().map(|(id, _)| *id)
    }
}

pub(super) enum WaitingSaveKind {
    InPlace,
    Request(SaveRequest),
}

pub(super) struct WaitingSave {
    pub(super) tab_id: TabId,
    pub(super) continuation: SaveContinuation,
    pub(super) kind: WaitingSaveKind,
}

pub(super) struct SaveState {
    pub(super) saving: HashMap<TabId, usize>,
    pub(super) auto_savers: HashMap<TabId, AutoSave>,
    pub(super) auto_save_setting: AutoSaveSetting,
    pub(super) auto_inflight: HashMap<TabId, SaveRequest>,
    pub(super) waiting_saves: VecDeque<WaitingSave>,
}

impl SaveState {
    pub(super) fn new() -> Self {
        Self {
            saving: HashMap::new(),
            auto_savers: HashMap::new(),
            auto_save_setting: AutoSaveSetting::default(),
            auto_inflight: HashMap::new(),
            waiting_saves: VecDeque::new(),
        }
    }

    pub(super) fn is_saving(&self, tab_id: TabId) -> bool {
        self.saving.contains_key(&tab_id) || self.waiting_saves.iter().any(|w| w.tab_id == tab_id)
    }

    pub(super) fn any_saving(&self) -> bool {
        !self.saving.is_empty() || !self.waiting_saves.is_empty()
    }

    pub(super) fn queue_waiting(&mut self, save: WaitingSave) {
        if let Some(index) = self
            .waiting_saves
            .iter()
            .position(|other| other.tab_id == save.tab_id)
        {
            if let Some(existing) = self.waiting_saves.remove(index) {
                self.waiting_saves
                    .insert(index, merge_waiting(existing, save));
            }
            return;
        }
        self.waiting_saves.push_back(save);
    }

    pub(super) fn take_waiting_saves(&mut self) -> Vec<WaitingSave> {
        self.waiting_saves.drain(..).collect()
    }

    pub(super) fn begin_saving(&mut self, tab_id: TabId) {
        *self.saving.entry(tab_id).or_insert(0) += 1;
    }

    pub(super) fn finish_saving(&mut self, tab_id: TabId) {
        if let Some(count) = self.saving.get_mut(&tab_id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.saving.remove(&tab_id);
            }
        }
    }

    pub(super) fn clear_tab(&mut self, tab_id: TabId) {
        self.auto_savers.remove(&tab_id);
        self.auto_inflight.remove(&tab_id);
        self.waiting_saves.retain(|save| save.tab_id != tab_id);
    }

    pub(super) fn set_auto_enabled(&mut self, enabled: bool) {
        self.auto_save_setting = AutoSaveSetting { enabled };
        for auto in self.auto_savers.values_mut() {
            auto.set_enabled(enabled);
        }
    }

    pub(super) fn cancel_auto(&mut self, tab_id: TabId) {
        if let Some(auto) = self.auto_savers.get_mut(&tab_id) {
            auto.cancel();
        }
    }

    pub(super) fn resume_auto(&mut self, tab_id: TabId) {
        if let Some(auto) = self.auto_savers.get_mut(&tab_id) {
            auto.resume();
        }
    }
}

fn continuation_strength(continuation: SaveContinuation) -> u8 {
    match continuation {
        SaveContinuation::Auto => 0,
        SaveContinuation::Manual => 1,
        SaveContinuation::CloseTab => 2,
        SaveContinuation::QuitSave => 3,
    }
}

fn merge_waiting(existing: WaitingSave, incoming: WaitingSave) -> WaitingSave {
    let existing_strength = continuation_strength(existing.continuation);
    let incoming_strength = continuation_strength(incoming.continuation);
    let continuation = if incoming_strength > existing_strength {
        incoming.continuation
    } else {
        existing.continuation
    };
    let kind = match (existing.kind, incoming.kind) {
        (WaitingSaveKind::Request(request), WaitingSaveKind::InPlace) => {
            WaitingSaveKind::Request(request)
        }
        (WaitingSaveKind::InPlace, kind) => kind,
        (WaitingSaveKind::Request(request), WaitingSaveKind::Request(_))
            if existing_strength > incoming_strength =>
        {
            WaitingSaveKind::Request(request)
        }
        (WaitingSaveKind::Request(_), WaitingSaveKind::Request(request)) => {
            WaitingSaveKind::Request(request)
        }
    };
    WaitingSave {
        tab_id: existing.tab_id,
        continuation,
        kind,
    }
}

pub(super) struct Dialogs {
    pub(super) dialog: Option<super::DialogState>,
    /// Questions that came up while another one was open, one per tab.
    waiting: VecDeque<super::SaveQuestion>,
    pub(super) pending_closes: VecDeque<PendingClose>,
    pub(super) quit_queue: VecDeque<TabId>,
    pub(super) quit_running: bool,
    pub(super) flush_after_quit: bool,
}

impl Dialogs {
    pub(super) fn new() -> Self {
        Self {
            dialog: None,
            waiting: VecDeque::new(),
            pending_closes: VecDeque::new(),
            quit_queue: VecDeque::new(),
            quit_running: false,
            flush_after_quit: false,
        }
    }

    /// Keeps `question` until the open one is answered, replacing an older one of the same tab.
    pub(super) fn wait_with(&mut self, question: super::SaveQuestion) {
        self.waiting.retain(|other| other.tab_id != question.tab_id);
        self.waiting.push_back(question);
    }

    pub(super) fn take_waiting(&mut self) -> Option<super::SaveQuestion> {
        self.waiting.pop_front()
    }

    pub(super) fn has_questions(&self) -> bool {
        self.dialog.is_some() || !self.waiting.is_empty()
    }

    pub(super) fn push_pending_close(&mut self, pending: PendingClose) {
        let duplicate = self.pending_closes.contains(&pending)
            || (pending == PendingClose::Quit && self.pending_closes.contains(&PendingClose::Quit));
        if !duplicate {
            self.pending_closes.push_back(pending);
        }
    }

    /// Drops the tabs still waiting to be closed.
    pub(super) fn forget_pending_tabs(&mut self) {
        self.pending_closes
            .retain(|pending| *pending == PendingClose::Quit);
    }

    pub(super) fn stop_quit_saves(&mut self) {
        self.quit_queue.clear();
        self.quit_running = false;
    }

    pub(super) fn can_drain(&self, saving: bool, overlay_open: bool) -> bool {
        !saving && self.dialog.is_none() && !overlay_open
    }
}

pub(super) struct RecentState {
    pub(super) recent: RecentFiles,
    pub(super) entries: Vec<RecentEntry>,
}

impl RecentState {
    pub(super) fn new() -> Self {
        Self {
            recent: RecentFiles::default(),
            entries: Vec::new(),
        }
    }

    pub(super) fn remember(&mut self, path: &Path) {
        self.recent.remember(path.to_path_buf());
        self.entries.retain(|entry| entry.path != path);
        self.entries.insert(
            0,
            RecentEntry {
                path: path.to_path_buf(),
                available: true,
            },
        );
        self.entries.truncate(RECENT_LIMIT);
    }

    pub(super) fn restore(&mut self, recent: RecentFiles, entries: Vec<RecentEntry>) {
        self.recent = recent;
        self.entries = entries;
    }

    pub(super) fn rename_path(&mut self, from: &std::path::Path, to: &std::path::Path) {
        self.recent.rename_path(from, to);
        for entry in &mut self.entries {
            if let Some(renamed) = remap_path(&entry.path, from, to) {
                entry.path = renamed;
            }
        }
    }

    pub(super) fn mark_removed(&mut self, removed: &std::path::Path) {
        for entry in &mut self.entries {
            if entry.path.starts_with(removed) {
                entry.available = false;
            }
        }
    }
}

fn remap_path(
    path: &std::path::Path,
    from: &std::path::Path,
    to: &std::path::Path,
) -> Option<PathBuf> {
    if path == from {
        return Some(to.to_path_buf());
    }
    path.strip_prefix(from).ok().map(|rest| to.join(rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kingfisher_app::arrange_tabs::Tabs;
    use kingfisher_app::save_game::{AutoSave, AutoSaveSetting};

    fn tab_id() -> TabId {
        Tabs::new().active().expect("start tab")
    }

    #[test]
    fn save_state_counts_jobs_and_disables_pending_auto_saves() {
        let id = tab_id();
        let mut state = SaveState::new();
        state.begin_saving(id);
        state.begin_saving(id);
        assert!(state.is_saving(id));
        state.finish_saving(id);
        assert!(state.is_saving(id));
        state.finish_saving(id);
        assert!(!state.any_saving());
        let mut auto = AutoSave::new(AutoSaveSetting::default());
        auto.schedule(std::time::Duration::ZERO);
        state.auto_savers.insert(id, auto);
        state.set_auto_enabled(false);
        assert!(!state.auto_save_setting.enabled);
        assert!(!state.auto_savers[&id].is_pending());
        assert_eq!(state.auto_savers[&id].deadline(), None);
        state.clear_tab(id);
        assert!(state.auto_savers.is_empty());
    }

    #[test]
    #[allow(
        clippy::cognitive_complexity,
        reason = "one test verifies dialog queues, clamps and open questions together"
    )]
    fn dialogs_deduplicate_pending_closes_and_compare_cleanups() {
        let id = tab_id();
        let mut dialogs = Dialogs::new();
        dialogs.push_pending_close(PendingClose::Quit);
        dialogs.push_pending_close(PendingClose::Quit);
        dialogs.push_pending_close(PendingClose::Tab(id));
        dialogs.push_pending_close(PendingClose::Tab(id));
        assert_eq!(dialogs.pending_closes.len(), 2);
        assert!(!dialogs.can_drain(true, false));
        assert!(!dialogs.can_drain(false, true));
        assert!(!dialogs.has_questions());
        dialogs.dialog = Some(super::super::DialogState::CloseTab(id));
        assert!(!dialogs.can_drain(false, false));
        assert!(dialogs.has_questions());
        dialogs.dialog = None;
        assert!(dialogs.can_drain(false, false));
        assert!(!dialogs.has_questions());
        dialogs.quit_queue.push_back(id);
        dialogs.quit_running = true;
        dialogs.stop_quit_saves();
        assert!(dialogs.quit_queue.is_empty());
        assert!(!dialogs.quit_running);
    }

    #[test]
    fn recent_state_updates_memory_at_once_and_serialises_writes_in_order() {
        let mut recent = RecentState::new();
        let first = PathBuf::from("/games/first.pgn");
        let second = PathBuf::from("/games/second.pgn");
        recent.remember(&first);
        recent.remember(&second);
        assert_eq!(
            recent
                .entries
                .iter()
                .map(|entry| &entry.path)
                .collect::<Vec<_>>(),
            vec![&second, &first]
        );
        assert!(recent.entries[0].available);
        let snapshot = recent.recent.clone();
        assert_eq!(snapshot.paths(), &[second, first]);
        let mut fresh = RecentState::new();
        fresh.restore(snapshot, Vec::new());
        assert_eq!(fresh.entries.len(), 0);
        assert_eq!(fresh.recent.paths().len(), 2);
    }

    fn waiting_save(
        tab_id: TabId,
        continuation: super::super::SaveContinuation,
        kind: WaitingSaveKind,
    ) -> WaitingSave {
        WaitingSave {
            tab_id,
            continuation,
            kind,
        }
    }

    #[test]
    fn queued_saves_keep_the_stronger_continuation_for_the_same_tab() {
        let id = tab_id();
        let mut state = SaveState::new();
        state.queue_waiting(waiting_save(
            id,
            super::super::SaveContinuation::Manual,
            WaitingSaveKind::InPlace,
        ));
        state.queue_waiting(waiting_save(
            id,
            super::super::SaveContinuation::Auto,
            WaitingSaveKind::InPlace,
        ));
        let waiting = state.take_waiting_saves();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].tab_id, id);
        assert_eq!(
            waiting[0].continuation,
            super::super::SaveContinuation::Manual
        );
        state.queue_waiting(waiting_save(
            id,
            super::super::SaveContinuation::CloseTab,
            WaitingSaveKind::InPlace,
        ));
        state.queue_waiting(waiting_save(
            id,
            super::super::SaveContinuation::Manual,
            WaitingSaveKind::InPlace,
        ));
        state.queue_waiting(waiting_save(
            id,
            super::super::SaveContinuation::QuitSave,
            WaitingSaveKind::InPlace,
        ));
        let waiting = state.take_waiting_saves();
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            waiting[0].continuation,
            super::super::SaveContinuation::QuitSave
        );
        assert!(matches!(waiting[0].kind, WaitingSaveKind::InPlace));
    }

    #[test]
    fn queued_saves_keep_an_explicit_save_as_over_a_later_in_place_save() {
        let id = tab_id();
        let request = SaveRequest::save_as(
            PathBuf::from("/other.pgn"),
            "1. e4 *".to_owned(),
            kingfisher_domain::edit_tree::Revision::from(0),
        );
        let mut state = SaveState::new();
        state.queue_waiting(waiting_save(
            id,
            super::super::SaveContinuation::CloseTab,
            WaitingSaveKind::Request(request),
        ));
        state.queue_waiting(waiting_save(
            id,
            super::super::SaveContinuation::QuitSave,
            WaitingSaveKind::InPlace,
        ));
        let waiting = state.take_waiting_saves();
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            waiting[0].continuation,
            super::super::SaveContinuation::QuitSave
        );
        match &waiting[0].kind {
            WaitingSaveKind::Request(request) => {
                assert_eq!(request.path(), Path::new("/other.pgn"));
            }
            WaitingSaveKind::InPlace => panic!("explicit save-as was replaced"),
        }
    }
}
