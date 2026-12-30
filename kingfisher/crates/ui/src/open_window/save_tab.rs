//! Manual saves, auto-save, reloads and decision dialogs.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin};
use kingfisher_app::remember_choice::{ChoiceStore, StoreError};
use kingfisher_app::save_game::{
    AutoSave, AutoSaveEvent, AutoSaveResult, AutoSaveSetting, ExistingTarget, SaveGameError,
    SaveOutcome, SaveRequest,
};

use super::report_problems::{
    prompt_problem, save_error_problem, save_io_problem, store_write_problem,
};
use super::{DialogState, SaveContinuation, SaveQuestion, SaveTask, Workspace};
use crate::save_game::save_error_spec;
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

pub(super) struct SaveDone {
    pub(super) request: SaveRequest,
    pub(super) outcome: Result<SaveOutcome, SaveGameError>,
}

struct FinishedSave {
    tab_id: TabId,
    continuation: SaveContinuation,
    done: SaveDone,
}

struct ReloadDone {
    tab_id: TabId,
    continuation: SaveContinuation,
    result: Result<kingfisher_app::locate_game::OpenedGame, SaveGameError>,
}

impl Workspace {
    pub(super) fn save_active(&mut self, save_as: bool, cx: &mut Context<Self>) {
        let Some(tab_id) = self.tabs.active() else {
            return;
        };
        if self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
            .is_none()
        {
            return;
        }
        if save_as {
            self.save_as_tab(tab_id, cx);
            return;
        }
        if let Some(request) = self.build_in_place_request(tab_id) {
            self.start_manual_save(
                SaveTask {
                    tab_id,
                    request,
                    continuation: SaveContinuation::Manual,
                },
                cx,
            );
        } else {
            self.save_as_tab(tab_id, cx);
        }
    }

    pub(super) fn build_in_place_request(&self, tab_id: TabId) -> Option<SaveRequest> {
        let game = self.tabs.tab(tab_id)?.content().as_game()?;
        let GameOrigin::File(place) = game.origin() else {
            return None;
        };
        Some(SaveRequest::in_place(
            place.clone(),
            game.pgn(),
            game.revision(),
        ))
    }

    fn save_as_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            return;
        };
        let pgn = game.pgn();
        let revision = game.revision();
        self.prompt_new_path(
            cx,
            Some("game.pgn"),
            move |workspace, result, cx| match result {
                Ok(Some(path)) => {
                    let request = SaveRequest::save_as(path, pgn, revision);
                    workspace.start_manual_save(
                        SaveTask {
                            tab_id,
                            request,
                            continuation: SaveContinuation::Manual,
                        },
                        cx,
                    );
                }
                Ok(None) => {}
                Err(error) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(prompt_problem(language, &error), cx);
                }
            },
        );
    }

    pub(super) fn start_manual_save(&mut self, task: SaveTask, cx: &mut Context<Self>) {
        let SaveTask {
            tab_id,
            request,
            continuation,
        } = task;
        *self.saving.entry(tab_id).or_insert(0) += 1;
        let service = Arc::clone(&self.services.save_service);
        let port = Arc::clone(&self.services.save_port);
        let returned = request.clone();
        self.spawn_job(
            cx,
            move || {
                let outcome = service.save(port.as_ref(), request);
                FinishedSave {
                    tab_id,
                    continuation,
                    done: SaveDone {
                        request: returned,
                        outcome,
                    },
                }
            },
            |workspace, finished, cx| workspace.save_finished(finished, cx),
        );
    }

    fn save_finished(&mut self, finished: FinishedSave, cx: &mut Context<Self>) {
        let FinishedSave {
            tab_id,
            continuation,
            done,
        } = finished;
        self.finish_saving(tab_id);
        match done.outcome {
            Ok(SaveOutcome::Saved(saved)) => {
                self.apply_saved(tab_id, &saved, cx);
                self.continue_after_save(tab_id, continuation, cx);
            }
            Ok(SaveOutcome::NeedsDecision(error)) => {
                self.show_save_question(
                    SaveQuestion {
                        tab_id,
                        request: done.request,
                        continuation,
                        error,
                    },
                    cx,
                );
            }
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(save_io_problem(language, &error), cx);
                self.abort_continuation(continuation, cx);
                self.drain_pending_closes(cx);
            }
        }
    }

    pub(super) fn finish_saving(&mut self, tab_id: TabId) {
        if let Some(count) = self.saving.get_mut(&tab_id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.saving.remove(&tab_id);
            }
        }
    }

    pub(super) fn apply_saved(
        &mut self,
        tab_id: TabId,
        saved: &kingfisher_app::save_game::SavedGame,
        cx: &mut Context<Self>,
    ) {
        self.tabs.apply_saved(tab_id, &saved.update());
        self.sync_tabs(cx);
        self.reload_active_game_view(cx);
        self.schedule_session(cx);
        cx.notify();
    }

    fn show_save_question(&mut self, question: SaveQuestion, cx: &mut Context<Self>) {
        if let Some(problem) = save_error_problem(Language::current(cx), &question.error) {
            self.emit_problem(problem, cx);
            self.abort_continuation(question.continuation, cx);
            return;
        }
        let language = Language::current(cx);
        let spec = save_error_spec(language, &question.error);
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialog = Some(DialogState::Save(question));
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn handle_save_choice(&mut self, choice: &str, cx: &mut Context<Self>) {
        let Some(DialogState::Save(question)) = self.dialog.take() else {
            return;
        };
        self.hide_decision_dialog(cx);
        let SaveQuestion {
            tab_id,
            request,
            continuation,
            ..
        } = question;
        match choice {
            "cancel" => self.abort_continuation(continuation, cx),
            "overwrite" => self.start_manual_save(
                SaveTask {
                    tab_id,
                    request: request.overwrite_changed(),
                    continuation,
                },
                cx,
            ),
            "convert_utf8" => self.start_manual_save(
                SaveTask {
                    tab_id,
                    request: request.convert_to_utf8(),
                    continuation,
                },
                cx,
            ),
            "replace" => self.start_manual_save(
                SaveTask {
                    tab_id,
                    request: request.with_existing(ExistingTarget::Replace),
                    continuation,
                },
                cx,
            ),
            "save_as" => self.prompt_save_as_continuation(tab_id, continuation, cx),
            "reload" => self.reload_from_disk(tab_id, continuation, cx),
            _ => self.abort_continuation(continuation, cx),
        }
        self.focus_active(cx);
    }

    pub(super) fn hide_decision_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.decision_dialog.update(cx, |view, cx| view.hide(cx));
    }

    fn prompt_save_as_continuation(
        &mut self,
        tab_id: TabId,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) {
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            self.abort_continuation(continuation, cx);
            return;
        };
        let pgn = game.pgn();
        let revision = game.revision();
        self.prompt_new_path(
            cx,
            Some("game.pgn"),
            move |workspace, result, cx| match result {
                Ok(Some(path)) => {
                    let request = SaveRequest::save_as(path, pgn, revision);
                    workspace.start_manual_save(
                        SaveTask {
                            tab_id,
                            request,
                            continuation,
                        },
                        cx,
                    );
                }
                Ok(None) => workspace.abort_continuation(continuation, cx),
                Err(error) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(prompt_problem(language, &error), cx);
                    workspace.abort_continuation(continuation, cx);
                }
            },
        );
    }

    fn reload_from_disk(
        &mut self,
        tab_id: TabId,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) {
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            self.abort_continuation(continuation, cx);
            return;
        };
        let GameOrigin::File(place) = game.origin() else {
            self.abort_continuation(continuation, cx);
            return;
        };
        let place = place.clone();
        let port = Arc::clone(&self.services.save_port);
        self.spawn_job(
            cx,
            move || {
                let result = kingfisher_app::save_game::reload_game(port.as_ref(), &place);
                ReloadDone {
                    tab_id,
                    continuation,
                    result,
                }
            },
            |workspace, done, cx| workspace.reload_finished(done, cx),
        );
    }

    fn reload_finished(&mut self, done: ReloadDone, cx: &mut Context<Self>) {
        let ReloadDone {
            tab_id,
            continuation,
            result,
        } = done;
        match result {
            Ok(opened) => {
                let replaced = self
                    .tabs
                    .replace_content(tab_id, TabContent::game(EditedGame::from_opened(opened)));
                if replaced.is_err() {
                    self.abort_continuation(continuation, cx);
                } else {
                    self.reset_active_for(tab_id);
                    self.sync_tabs(cx);
                    self.schedule_session(cx);
                    self.refresh_active_view(cx);
                    self.continue_after_save(tab_id, continuation, cx);
                }
            }
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(save_io_problem(language, &error), cx);
                self.abort_continuation(continuation, cx);
            }
        }
        self.focus_active(cx);
    }

    fn reset_active_for(&mut self, tab_id: TabId) {
        if self.tabs.active() == Some(tab_id) {
            self.active_view = None;
            self.active_slot = None;
            self.active_analysis = None;
        }
    }

    pub(super) fn continue_after_save(
        &mut self,
        tab_id: TabId,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) {
        if let Some(auto) = self.auto_savers.get_mut(&tab_id) {
            auto.cancel();
            auto.resume();
        }
        match continuation {
            SaveContinuation::Manual => self.drain_pending_closes(cx),
            SaveContinuation::Auto => {
                if let Some(auto) = self.auto_savers.get_mut(&tab_id) {
                    auto.resume();
                }
                self.drain_pending_closes(cx);
            }
            SaveContinuation::CloseTab => {
                self.request_close_tab_again(tab_id, cx);
            }
            SaveContinuation::QuitSave => self.continue_quit_saves(cx),
        }
        cx.notify();
    }

    pub(super) fn abort_continuation(
        &mut self,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) {
        if matches!(continuation, SaveContinuation::QuitSave) {
            self.quit_queue.clear();
            self.quit_running = false;
        }
        self.hide_decision_dialog(cx);
        self.drain_pending_closes(cx);
        cx.notify();
    }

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
