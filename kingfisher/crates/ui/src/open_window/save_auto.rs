//! Debounced auto-save scheduling and results for game tabs.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::save_game::{AutoSave, AutoSaveEvent, AutoSaveResult, AutoSaveSetting};

use super::report_problems::{job_failure_problem, save_io_problem, store_write_problem};
use super::{JobFailure, SaveContinuation, SaveQuestion, Workspace};
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn set_auto_save(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let setting = AutoSaveSetting { enabled };
        self.saving.set_auto_enabled(enabled);
        self.sync_start_page(cx);
        let choices = Arc::clone(&self.services.workspace.choices);
        self.spawn_job(
            cx,
            move || setting.save(choices.as_ref()),
            |workspace, result, cx| match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(store_write_problem(language, &error), cx);
                }
                Err(failure) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(job_failure_problem(language, failure), cx);
                }
            },
        );
        self.arm_timer(cx);
        cx.notify();
    }

    pub(super) fn schedule_auto_save(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if !self.saving.auto_save_setting.enabled {
            return;
        }
        let now = self.services.now();
        let setting = self.saving.auto_save_setting;
        let auto = self
            .saving
            .auto_savers
            .entry(tab_id)
            .or_insert_with(|| AutoSave::new(setting));
        auto.schedule(now);
        self.arm_timer(cx);
        cx.notify();
    }

    pub(super) fn tick_auto_save(&mut self, cx: &mut Context<Self>) {
        if !self.saving.auto_save_setting.enabled
            || !self.init_done
            || self.dialogs.dialog.is_some()
        {
            return;
        }
        let now = self.services.now();
        let ids: Vec<TabId> = self.saving.auto_savers.keys().copied().collect();
        for tab_id in ids {
            if self.saving.auto_inflight.contains_key(&tab_id)
                || self.saving.saving.contains_key(&tab_id)
            {
                continue;
            }
            let due = self
                .saving
                .auto_savers
                .get(&tab_id)
                .is_some_and(|auto| auto.is_due(now));
            if !due {
                continue;
            }
            let request = self.build_in_place_request(tab_id);
            let taken = self
                .saving
                .auto_savers
                .get_mut(&tab_id)
                .and_then(|auto| auto.take_save_request(now, || request.clone()));
            if let Some(request) = taken {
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
        self.saving.auto_inflight.insert(tab_id, snapshot);
        self.saving.begin_saving(tab_id);
        let service = Arc::clone(&self.services.game.save_service);
        let port = Arc::clone(&self.services.game.save_port);
        self.spawn_job(
            cx,
            move || request.run(service.as_ref(), port.as_ref()),
            move |workspace, result, cx| match result {
                Ok(result) => workspace.auto_save_finished(tab_id, result, cx),
                Err(failure) => workspace.auto_save_job_failed(tab_id, failure, cx),
            },
        );
    }

    fn auto_save_job_failed(&mut self, tab_id: TabId, failure: JobFailure, cx: &mut Context<Self>) {
        self.saving.auto_inflight.remove(&tab_id);
        self.saving.finish_saving(tab_id);
        if let Some(auto) = self.saving.auto_savers.get_mut(&tab_id) {
            auto.pause();
        }
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.drain_pending_closes(cx);
        self.arm_timer(cx);
        cx.notify();
    }

    fn auto_save_finished(
        &mut self,
        tab_id: TabId,
        result: AutoSaveResult,
        cx: &mut Context<Self>,
    ) {
        self.saving.auto_inflight.remove(&tab_id);
        self.saving.finish_saving(tab_id);
        let Some(event) = self
            .saving
            .auto_savers
            .get_mut(&tab_id)
            .map(|auto| auto.take_result(result))
        else {
            self.drain_pending_closes(cx);
            self.arm_timer(cx);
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
        self.arm_timer(cx);
        cx.notify();
    }
}
