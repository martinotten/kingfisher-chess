//! Grouped per-window state: saving, active tab, dialogs and recent files.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::Entity;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::open_game::{RECENT_LIMIT, RecentEntry, RecentFiles};
use kingfisher_app::save_game::{AutoSave, AutoSaveSetting, SaveRequest};

use super::PendingClose;
use super::analyse_tab::ActiveAnalysis;
use crate::edit_game::{EditGameView, GameSnapshot};

pub(super) struct ActivePanel {
    pub(super) view: Option<(TabId, Entity<EditGameView>)>,
    pub(super) slot: Option<Rc<std::cell::RefCell<Option<GameSnapshot>>>>,
    pub(super) analysis: Option<ActiveAnalysis>,
}

impl ActivePanel {
    pub(super) fn new() -> Self {
        Self {
            view: None,
            slot: None,
            analysis: None,
        }
    }

    pub(super) fn clear(&mut self) {
        self.view = None;
        self.slot = None;
        self.analysis = None;
    }

    pub(super) fn clear_for(&mut self, tab_id: TabId) {
        if self.view.as_ref().is_some_and(|(id, _)| *id == tab_id) {
            self.clear();
        }
    }

    pub(super) fn view_id(&self) -> Option<TabId> {
        self.view.as_ref().map(|(id, _)| *id)
    }
}

pub(super) struct SaveState {
    pub(super) saving: HashMap<TabId, usize>,
    pub(super) auto_savers: HashMap<TabId, AutoSave>,
    pub(super) auto_save_setting: AutoSaveSetting,
    pub(super) auto_inflight: HashMap<TabId, SaveRequest>,
}

impl SaveState {
    pub(super) fn new() -> Self {
        Self {
            saving: HashMap::new(),
            auto_savers: HashMap::new(),
            auto_save_setting: AutoSaveSetting::default(),
            auto_inflight: HashMap::new(),
        }
    }

    pub(super) fn is_saving(&self, tab_id: TabId) -> bool {
        self.saving.contains_key(&tab_id)
    }

    pub(super) fn any_saving(&self) -> bool {
        !self.saving.is_empty()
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

    pub(super) fn stop_quit_saves(&mut self) {
        self.quit_queue.clear();
        self.quit_running = false;
    }

    pub(super) fn can_drain(&self, saving: bool, chooser_open: bool) -> bool {
        !saving && self.dialog.is_none() && !chooser_open
    }
}

pub(super) struct RecentState {
    pub(super) recent: RecentFiles,
    pub(super) entries: Vec<RecentEntry>,
    pending_writes: VecDeque<PathBuf>,
    writing: bool,
}

impl RecentState {
    pub(super) fn new() -> Self {
        Self {
            recent: RecentFiles::default(),
            entries: Vec::new(),
            pending_writes: VecDeque::new(),
            writing: false,
        }
    }

    pub(super) fn remember(&mut self, path: PathBuf) {
        self.recent.remember(path.clone());
        self.entries.retain(|entry| entry.path != path);
        self.entries.insert(
            0,
            RecentEntry {
                path: path.clone(),
                available: true,
            },
        );
        self.entries.truncate(RECENT_LIMIT);
        self.pending_writes.push_back(path);
    }

    pub(super) fn start_next_write(&mut self) -> Option<(RecentFiles, PathBuf)> {
        if self.writing {
            return None;
        }
        let path = self.pending_writes.front()?.clone();
        self.writing = true;
        Some((self.recent.clone(), path))
    }

    pub(super) fn finish_write(&mut self) {
        self.writing = false;
        self.pending_writes.pop_front();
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
        recent.remember(first.clone());
        recent.remember(second.clone());
        assert_eq!(
            recent
                .entries
                .iter()
                .map(|entry| &entry.path)
                .collect::<Vec<_>>(),
            vec![&second, &first]
        );
        assert!(recent.entries[0].available);
        let (snapshot, path) = recent.start_next_write().expect("first write");
        assert_eq!(path, first);
        assert!(snapshot.paths().contains(&second));
        assert!(recent.start_next_write().is_none());
        recent.finish_write();
        let (_, path) = recent.start_next_write().expect("second write");
        assert_eq!(path, second);
        recent.finish_write();
        assert!(recent.start_next_write().is_none());
        let mut fresh = RecentState::new();
        fresh.restore(snapshot, Vec::new());
        assert_eq!(fresh.entries.len(), 0);
        assert_eq!(fresh.recent.paths().len(), 2);
    }
}
