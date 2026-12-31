//! Ordered writes of remembered settings and the values they carry.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::allow_network::save_enabled;
use kingfisher_app::install_engine::InstalledEngines;
use kingfisher_app::open_game::RecentFiles;
use kingfisher_app::remember_choice::{ChoiceStore, Next, SaveInOrder, StoreError, Write};
use kingfisher_app::remember_window::{
    WindowPlacement, save as save_window_placement, save_sidebar_visible,
};
use kingfisher_app::save_game::AutoSaveSetting;

use super::report_problems::{job_failure_problem, store_write_problem};
use super::{JobFailure, Workspace};
use crate::translate_text::Language;

/// Writes one remembered value through the flow that owns it, off the UI thread.
type StoreWrite = Arc<dyn Fn(&dyn ChoiceStore) -> Result<(), StoreError> + Send + Sync>;

const PERMISSION_KEY: &str = "allow_network.enabled";
const AUTO_SAVE_KEY: &str = "save_game.auto_save";
const PLACEMENT_KEY: &str = "remember_window.placement";
const SIDEBAR_KEY: &str = "remember_window.sidebar";
const RECENT_KEY: &str = "open_game.recent";

/// One ordered writer per stored value owned by the window shell.
pub(super) struct OrderedSaves {
    slots: std::collections::BTreeMap<&'static str, SaveInOrder<StoreWrite>>,
}

impl OrderedSaves {
    pub(super) fn new() -> Self {
        Self {
            slots: std::collections::BTreeMap::new(),
        }
    }

    pub(super) fn is_settled(&self) -> bool {
        self.slots.values().all(SaveInOrder::is_settled)
    }

    fn save(&mut self, key: &'static str, value: StoreWrite) -> Option<Write<StoreWrite>> {
        self.slots.entry(key).or_default().save(value)
    }
}

impl Workspace {
    /// Writes a remembered value. A newer value for the same `key` replaces a waiting one.
    pub(super) fn save_setting_in_order(
        &mut self,
        key: &'static str,
        write: impl Fn(&dyn ChoiceStore) -> Result<(), StoreError> + Send + Sync + 'static,
        cx: &mut Context<Self>,
    ) {
        if let Some(write) = self.saves.save(key, Arc::new(write)) {
            self.start_setting_write(key, write, cx);
        }
    }

    pub(super) fn save_permission_in_order(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.save_setting_in_order(
            PERMISSION_KEY,
            move |store| save_enabled(store, enabled),
            cx,
        );
    }

    pub(super) fn save_auto_save_in_order(
        &mut self,
        setting: AutoSaveSetting,
        cx: &mut Context<Self>,
    ) {
        self.save_setting_in_order(AUTO_SAVE_KEY, move |store| setting.save(store), cx);
    }

    pub(super) fn save_placement_in_order(
        &mut self,
        placement: WindowPlacement,
        cx: &mut Context<Self>,
    ) {
        self.save_setting_in_order(
            PLACEMENT_KEY,
            move |store| save_window_placement(store, placement),
            cx,
        );
    }

    pub(super) fn save_sidebar_in_order(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.save_setting_in_order(
            SIDEBAR_KEY,
            move |store| save_sidebar_visible(store, visible),
            cx,
        );
    }

    pub(super) fn save_recent_in_order(&mut self, recent: RecentFiles, cx: &mut Context<Self>) {
        self.save_setting_in_order(RECENT_KEY, move |store| recent.save(store), cx);
    }

    fn start_setting_write(
        &mut self,
        key: &'static str,
        write: Write<StoreWrite>,
        cx: &mut Context<Self>,
    ) {
        let value = write.into_value();
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || value(choices.as_ref()),
            move |workspace, result, cx| {
                let succeeded = workspace.report_save_result(result, cx);
                let next = workspace.saves.slots.get_mut(key).and_then(|slot| {
                    match slot.finished(succeeded) {
                        Next::Write(write) => Some(write),
                        Next::Failed(_) | Next::Done => None,
                    }
                });
                if let Some(write) = next {
                    workspace.start_setting_write(key, write, cx);
                }
                workspace.drain_pending_closes(cx);
            },
        );
    }

    /// Retries failed stored values once when the window is closing.
    pub(super) fn retry_failed_saves(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<&'static str> = self.saves.slots.keys().copied().collect();
        for key in keys {
            let write = self
                .saves
                .slots
                .get_mut(key)
                .and_then(SaveInOrder::retry_for_close);
            if let Some(write) = write {
                self.start_setting_write(key, write, cx);
            }
        }
        if let Some(write) = self.install_flow.retry_save_for_close() {
            self.start_engine_write(write, cx);
        }
        if let Some(write) = self.files.retry_save_for_close() {
            self.start_root_write(write, cx);
        }
    }

    pub(super) fn start_engine_write(
        &mut self,
        write: Write<InstalledEngines>,
        cx: &mut Context<Self>,
    ) {
        let value = write.into_value();
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || value.save(choices.as_ref()),
            move |workspace, result, cx| {
                let succeeded = workspace.report_save_result(result, cx);
                if let Next::Write(write) = workspace.install_flow.save_finished(succeeded) {
                    workspace.start_engine_write(write, cx);
                }
                workspace.drain_pending_closes(cx);
            },
        );
    }

    fn report_save_result(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
        cx: &mut Context<Self>,
    ) -> bool {
        match result {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                let language = Language::current(cx);
                self.emit_problem(store_write_problem(language, &error), cx);
                false
            }
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
                false
            }
        }
    }

    fn choices(&self) -> Arc<dyn ChoiceStore> {
        Arc::clone(&self.services.workspace.choices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_save_completion_hands_a_newer_waiting_value_straight_to_the_writer() {
        let mut slot: SaveInOrder<u8> = SaveInOrder::new();
        assert!(slot.save(1).is_some());
        assert!(slot.save(2).is_none());
        assert!(matches!(slot.finished(false), Next::Write(write) if write.value() == &2));
        assert!(slot.finished(false).eq(&Next::Failed(2)));
        let retried = slot.retry().expect("failed value is kept");
        assert_eq!(retried.value(), &2);
        assert!(slot.finished(true).eq(&Next::Done));
        assert!(slot.is_settled());
    }
}
