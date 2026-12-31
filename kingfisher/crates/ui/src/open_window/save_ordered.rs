//! Ordered writes of remembered settings and the values they carry.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::allow_network::save_enabled;
use kingfisher_app::explore_position::save_database as save_explorer_database;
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

trait StoredChoice: Clone + Send + 'static {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError>;
}

#[derive(Clone)]
struct NetworkAllowed(bool);

impl StoredChoice for NetworkAllowed {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_enabled(store, self.0)
    }
}

#[derive(Clone)]
struct SavedAutoSave(AutoSaveSetting);

impl StoredChoice for SavedAutoSave {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.0.save(store)
    }
}

#[derive(Clone)]
struct SavedPlacement(WindowPlacement);

impl StoredChoice for SavedPlacement {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_window_placement(store, self.0)
    }
}

#[derive(Clone)]
struct SidebarShown(bool);

impl StoredChoice for SidebarShown {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_sidebar_visible(store, self.0)
    }
}

impl StoredChoice for RecentFiles {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.save(store)
    }
}

#[derive(Clone)]
struct ExplorerDatabase(std::path::PathBuf);

impl StoredChoice for ExplorerDatabase {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_explorer_database(store, &self.0)
    }
}

/// One ordered writer per stored value owned by the window shell.
pub(super) struct OrderedSaves {
    permission: SaveInOrder<NetworkAllowed>,
    auto_save: SaveInOrder<SavedAutoSave>,
    placement: SaveInOrder<SavedPlacement>,
    sidebar: SaveInOrder<SidebarShown>,
    recent: SaveInOrder<RecentFiles>,
    explorer_database: SaveInOrder<ExplorerDatabase>,
}

impl OrderedSaves {
    pub(super) fn new() -> Self {
        Self {
            permission: SaveInOrder::new(),
            auto_save: SaveInOrder::new(),
            placement: SaveInOrder::new(),
            sidebar: SaveInOrder::new(),
            recent: SaveInOrder::new(),
            explorer_database: SaveInOrder::new(),
        }
    }

    pub(super) fn is_settled(&self) -> bool {
        self.permission.is_settled()
            && self.auto_save.is_settled()
            && self.placement.is_settled()
            && self.sidebar.is_settled()
            && self.recent.is_settled()
            && self.explorer_database.is_settled()
    }
}

impl Workspace {
    pub(super) fn save_permission_in_order(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(write) = self.saves.permission.save(NetworkAllowed(enabled)) {
            self.start_setting_write(|saves| &mut saves.permission, write, cx);
        }
    }

    pub(super) fn save_auto_save_in_order(
        &mut self,
        setting: AutoSaveSetting,
        cx: &mut Context<Self>,
    ) {
        if let Some(write) = self.saves.auto_save.save(SavedAutoSave(setting)) {
            self.start_setting_write(|saves| &mut saves.auto_save, write, cx);
        }
    }

    pub(super) fn save_placement_in_order(
        &mut self,
        placement: WindowPlacement,
        cx: &mut Context<Self>,
    ) {
        if let Some(write) = self.saves.placement.save(SavedPlacement(placement)) {
            self.start_setting_write(|saves| &mut saves.placement, write, cx);
        }
    }

    pub(super) fn save_sidebar_in_order(&mut self, visible: bool, cx: &mut Context<Self>) {
        if let Some(write) = self.saves.sidebar.save(SidebarShown(visible)) {
            self.start_setting_write(|saves| &mut saves.sidebar, write, cx);
        }
    }

    pub(super) fn save_recent_in_order(&mut self, recent: RecentFiles, cx: &mut Context<Self>) {
        if let Some(write) = self.saves.recent.save(recent) {
            self.start_setting_write(|saves| &mut saves.recent, write, cx);
        }
    }

    pub(super) fn save_explorer_database_in_order(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if let Some(write) = self.saves.explorer_database.save(ExplorerDatabase(path)) {
            self.start_setting_write(|saves| &mut saves.explorer_database, write, cx);
        }
    }

    fn start_setting_write<T: StoredChoice>(
        &mut self,
        slot: fn(&mut OrderedSaves) -> &mut SaveInOrder<T>,
        write: Write<T>,
        cx: &mut Context<Self>,
    ) {
        let value = write.into_value();
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || value.persist(choices.as_ref()),
            move |workspace, result, cx| {
                let succeeded = workspace.report_save_result(result, cx);
                if let Next::Write(write) = slot(&mut workspace.saves).finished(succeeded) {
                    workspace.start_setting_write(slot, write, cx);
                }
                workspace.drain_pending_closes(cx);
            },
        );
    }

    /// Retries failed stored values once when the window is closing.
    pub(super) fn retry_failed_saves(&mut self, cx: &mut Context<Self>) {
        if let Some(write) = self.saves.permission.retry_for_close() {
            self.start_setting_write(|saves| &mut saves.permission, write, cx);
        }
        if let Some(write) = self.saves.auto_save.retry_for_close() {
            self.start_setting_write(|saves| &mut saves.auto_save, write, cx);
        }
        if let Some(write) = self.saves.placement.retry_for_close() {
            self.start_setting_write(|saves| &mut saves.placement, write, cx);
        }
        if let Some(write) = self.saves.sidebar.retry_for_close() {
            self.start_setting_write(|saves| &mut saves.sidebar, write, cx);
        }
        if let Some(write) = self.saves.recent.retry_for_close() {
            self.start_setting_write(|saves| &mut saves.recent, write, cx);
        }
        if let Some(write) = self.saves.explorer_database.retry_for_close() {
            self.start_setting_write(|saves| &mut saves.explorer_database, write, cx);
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
