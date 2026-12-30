//! Debounced auto-save scheduling and results for game tabs.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::remember_choice::{ChoiceStore, StoreError};
use kingfisher_app::save_game::{AutoSave, AutoSaveEvent, AutoSaveResult, AutoSaveSetting};

use super::report_problems::{save_io_problem, store_write_problem};
use super::{SaveContinuation, SaveQuestion, Workspace};
use crate::translate_text::Language;

struct DiscardStore;

impl ChoiceStore for DiscardStore {
    fn read(&self, _: &str) -> Option<String> {
        None
    }

    fn write(&self, _: &str, _: &str) -> Result<(), StoreError> {
        Ok(())
    }
}

impl Workspace {
    pub(super) fn set_auto_save(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let setting = AutoSaveSetting { enabled };
        self.auto_save_setting = setting;
        for auto in self.auto_savers.values_mut() {
            drop(auto.set_enabled(&DiscardStore, enabled));
            if enabled {
                auto.resume();
            }
        }
        self.sync_start_page(cx);
        let choices = Arc::clone(&self.services.choices);
        self.spawn_job(
            cx,
            move || setting.save(choices.as_ref()),
            |workspace, result, cx| {
                if let Err(error) = result {
                    let language = Language::current(cx);
                    workspace.emit_problem(store_write_problem(language, &error), cx);
                }
            },
        );
        cx.notify();
    }

    pub(super) fn schedule_auto_save(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if !self.auto_save_setting.enabled {
            return;
        }
        let now = self.services.now();
        let setting = self.auto_save_setting;
        let auto = self
            .auto_savers
            .entry(tab_id)
            .or_insert_with(|| AutoSave::new(setting));
        auto.schedule(now);
        cx.notify();
    }

    pub(super) fn tick_auto_save(&mut self, cx: &mut Context<Self>) {
        if !self.auto_save_setting.enabled || !self.init_done {
            return;
        }
        let now = self.services.now();
        let ids: Vec<TabId> = self.auto_savers.keys().copied().collect();
        for tab_id in ids {
            if self.auto_inflight.contains_key(&tab_id) || self.saving.contains_key(&tab_id) {
                continue;
            }
            let request = self.build_in_place_request(tab_id);
            let due = self
                .auto_savers
                .get_mut(&tab_id)
                .and_then(|auto| auto.take_save_request(now, || request.clone()));
            if let Some(request) = due {
                self.submit_auto_request(tab_id, request, cx);
            }
        }
    }

    fn submit_auto_request(
        &mut self,
        tab_id: TabId,
        request: kingfisher_app::save_game::AutoSaveRequest,
        cx: &mut Context<Self>,
    ) {
        let snapshot = request.request().clone();
        self.auto_inflight.insert(tab_id, snapshot);
        *self.saving.entry(tab_id).or_insert(0) += 1;
        let service = Arc::clone(&self.services.save_service);
        let port = Arc::clone(&self.services.save_port);
        self.spawn_job(
            cx,
            move || request.run(service.as_ref(), port.as_ref()),
            move |workspace, result, cx| workspace.auto_save_finished(tab_id, result, cx),
        );
    }

    fn auto_save_finished(
        &mut self,
        tab_id: TabId,
        result: AutoSaveResult,
        cx: &mut Context<Self>,
    ) {
        self.auto_inflight.remove(&tab_id);
        self.finish_saving(tab_id);
        let Some(event) = self
            .auto_savers
            .get_mut(&tab_id)
            .map(|auto| auto.take_result(result))
        else {
            self.drain_pending_closes(cx);
            return;
        };
        match event {
            AutoSaveEvent::Saved(saved) => {
                self.apply_saved(tab_id, &saved, cx);
                self.drain_pending_closes(cx);
            }
            AutoSaveEvent::NeedsDecision { error, .. } => {
                let request = self.build_in_place_request(tab_id);
                if let Some(request) = request {
                    self.show_save_question(
                        SaveQuestion {
                            tab_id,
                            request,
                            continuation: SaveContinuation::Auto,
                            error,
                        },
                        cx,
                    );
                } else {
                    let language = Language::current(cx);
                    self.emit_problem(save_io_problem(language, &error), cx);
                    self.drain_pending_closes(cx);
                }
            }
            AutoSaveEvent::Failed { error, .. } => {
                let language = Language::current(cx);
                self.emit_problem(save_io_problem(language, &error), cx);
                self.drain_pending_closes(cx);
            }
        }
        cx.notify();
    }
}
