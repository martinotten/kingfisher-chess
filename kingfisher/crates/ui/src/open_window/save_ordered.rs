//! Ordered writes of remembered settings and the values they carry.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::allow_network::save_enabled;
use kingfisher_app::install_engine::InstalledEngines;
use kingfisher_app::open_game::RecentFiles;
use kingfisher_app::play_sound::SoundSettings;
use kingfisher_app::remember_choice::{ChoiceStore, Next, SaveInOrder, StoreError, Write};
use kingfisher_app::remember_window::{
    WindowPlacement, save as save_window_placement, save_sidebar_visible,
};
use kingfisher_app::save_game::AutoSaveSetting;

use super::report_problems::{job_failure_problem, store_write_problem};
use super::{JobFailure, Workspace};
use crate::apply_theme::ThemeSettings;
use crate::draw_board::BoardDisplay;
use crate::translate_text::{Language, LanguageSetting};

/// A remembered value written off the UI thread in order.
pub(super) trait StoredChoice: Send + 'static {
    /// Writes this value through the flow that owns it.
    ///
    /// # Errors
    ///
    /// Returns the store error reported by the owning flow.
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError>;

    /// Copies this value for retrying and newer writes.
    fn clone_stored(&self) -> Box<dyn StoredChoice>;
}

impl Clone for Box<dyn StoredChoice> {
    fn clone(&self) -> Self {
        self.clone_stored()
    }
}

#[derive(Clone)]
struct NetworkAllowed(bool);

impl StoredChoice for NetworkAllowed {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_enabled(store, self.0)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct SavedAutoSave(AutoSaveSetting);

impl StoredChoice for SavedAutoSave {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.0.save(store)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct SavedPlacement(WindowPlacement);

impl StoredChoice for SavedPlacement {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_window_placement(store, self.0)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct SidebarShown(bool);

impl StoredChoice for SidebarShown {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        save_sidebar_visible(store, self.0)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

impl StoredChoice for RecentFiles {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.save(store)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct SavedTheme(ThemeSettings);

impl StoredChoice for SavedTheme {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.0.save(store)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct SavedLanguage(LanguageSetting);

impl StoredChoice for SavedLanguage {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.0.save(store)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct SavedBoardDisplay(BoardDisplay);

impl StoredChoice for SavedBoardDisplay {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.0.save(store)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct SavedSound(SoundSettings);

impl StoredChoice for SavedSound {
    fn persist(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.0.save(store)
    }

    fn clone_stored(&self) -> Box<dyn StoredChoice> {
        Box::new(self.clone())
    }
}

const PERMISSION_KEY: &str = "allow_network.enabled";
const AUTO_SAVE_KEY: &str = "save_game.auto_save";
const PLACEMENT_KEY: &str = "remember_window.placement";
const SIDEBAR_KEY: &str = "remember_window.sidebar";
const RECENT_KEY: &str = "open_game.recent";
const THEME_KEY: &str = "apply_theme";
const LANGUAGE_KEY: &str = "translate_text.language";
const BOARD_DISPLAY_KEY: &str = "draw_board";
const SOUND_KEY: &str = "play_sound";

/// One ordered writer per stored value owned by the window shell and settings.
pub(super) struct OrderedSaves {
    slots: BTreeMap<&'static str, SaveInOrder<Box<dyn StoredChoice>>>,
}

impl OrderedSaves {
    pub(super) fn new() -> Self {
        Self {
            slots: BTreeMap::new(),
        }
    }

    pub(super) fn is_settled(&self) -> bool {
        self.slots.values().all(SaveInOrder::is_settled)
    }

    fn save(
        &mut self,
        key: &'static str,
        value: Box<dyn StoredChoice>,
    ) -> Option<Write<Box<dyn StoredChoice>>> {
        self.slots.entry(key).or_default().save(value)
    }
}

impl Workspace {
    pub(super) fn save_setting_in_order(
        &mut self,
        key: &'static str,
        value: Box<dyn StoredChoice>,
        cx: &mut Context<Self>,
    ) {
        if let Some(write) = self.saves.save(key, value) {
            self.start_setting_write(key, write, cx);
        }
    }

    pub(super) fn save_permission_in_order(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.save_setting_in_order(PERMISSION_KEY, Box::new(NetworkAllowed(enabled)), cx);
    }

    pub(super) fn save_auto_save_in_order(
        &mut self,
        setting: AutoSaveSetting,
        cx: &mut Context<Self>,
    ) {
        self.save_setting_in_order(AUTO_SAVE_KEY, Box::new(SavedAutoSave(setting)), cx);
    }

    pub(super) fn save_placement_in_order(
        &mut self,
        placement: WindowPlacement,
        cx: &mut Context<Self>,
    ) {
        self.save_setting_in_order(PLACEMENT_KEY, Box::new(SavedPlacement(placement)), cx);
    }

    pub(super) fn save_sidebar_in_order(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.save_setting_in_order(SIDEBAR_KEY, Box::new(SidebarShown(visible)), cx);
    }

    pub(super) fn save_recent_in_order(&mut self, recent: RecentFiles, cx: &mut Context<Self>) {
        self.save_setting_in_order(RECENT_KEY, Box::new(recent), cx);
    }

    pub(super) fn save_theme_in_order(&mut self, theme: ThemeSettings, cx: &mut Context<Self>) {
        self.save_setting_in_order(THEME_KEY, Box::new(SavedTheme(theme)), cx);
    }

    pub(super) fn save_language_in_order(
        &mut self,
        language: LanguageSetting,
        cx: &mut Context<Self>,
    ) {
        self.save_setting_in_order(LANGUAGE_KEY, Box::new(SavedLanguage(language)), cx);
    }

    pub(super) fn save_board_display_in_order(
        &mut self,
        display: BoardDisplay,
        cx: &mut Context<Self>,
    ) {
        self.save_setting_in_order(BOARD_DISPLAY_KEY, Box::new(SavedBoardDisplay(display)), cx);
    }

    pub(super) fn save_sound_in_order(
        &mut self,
        sound: SoundSettings,
        cx: &mut Context<Self>,
    ) {
        self.save_setting_in_order(SOUND_KEY, Box::new(SavedSound(sound)), cx);
    }

    fn start_setting_write(
        &mut self,
        key: &'static str,
        write: Write<Box<dyn StoredChoice>>,
        cx: &mut Context<Self>,
    ) {
        let value = write.into_value();
        let choices = self.choices();
        self.spawn_job(
            cx,
            move || value.persist(choices.as_ref()),
            move |workspace, result, cx| {
                let succeeded = workspace.report_save_result(result, cx);
                let next = workspace
                    .saves
                    .slots
                    .get_mut(key)
                    .and_then(|slot| match slot.finished(succeeded) {
                        Next::Write(write) => Some(write),
                        Next::Failed(_) | Next::Done => None,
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
