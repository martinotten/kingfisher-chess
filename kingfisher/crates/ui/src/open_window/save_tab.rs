//! Manual saves, auto-save, reloads and decision dialogs.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin};
use kingfisher_app::save_game::{SaveGameError, SaveOutcome, SaveRequest};

use super::report_problems::{job_failure_problem, prompt_problem, save_io_problem};
use super::{JobFailure, SaveContinuation, SaveQuestion, SaveTask, Workspace};
use crate::translate_text::Language;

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

struct SaveFailure {
    tab_id: TabId,
    continuation: SaveContinuation,
}

impl Workspace {
    pub(super) fn save_active(&mut self, save_as: bool, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            let Some(tab_id) = ws.tabs.active() else {
                return;
            };
            if ws
                .tabs
                .tab(tab_id)
                .and_then(|tab| tab.content().as_game())
                .is_none()
            {
                return;
            }
            if save_as {
                ws.save_as_tab(tab_id, cx);
                return;
            }
            if let Some(request) = ws.build_in_place_request(tab_id) {
                ws.start_manual_save(
                    SaveTask {
                        tab_id,
                        request,
                        continuation: SaveContinuation::Manual,
                    },
                    cx,
                );
            } else {
                ws.save_as_tab(tab_id, cx);
            }
        });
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
        self.saving.begin_saving(tab_id);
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
            move |workspace, finished, cx| match finished {
                Ok(finished) => workspace.save_finished(finished, cx),
                Err(failure) => {
                    let failed = SaveFailure {
                        tab_id,
                        continuation,
                    };
                    workspace.save_job_failed(&failed, failure, cx);
                }
            },
        );
    }

    fn save_job_failed(
        &mut self,
        failed: &SaveFailure,
        failure: JobFailure,
        cx: &mut Context<Self>,
    ) {
        self.saving.finish_saving(failed.tab_id);
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.abort_continuation(failed.continuation, cx);
        self.drain_pending_closes(cx);
    }

    fn save_finished(&mut self, finished: FinishedSave, cx: &mut Context<Self>) {
        let FinishedSave {
            tab_id,
            continuation,
            done,
        } = finished;
        self.saving.finish_saving(tab_id);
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

    pub(super) fn hide_decision_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialogs.dialog = None;
        self.decision_dialog.update(cx, |view, cx| view.hide(cx));
    }

    pub(super) fn prompt_save_as_continuation(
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

    pub(super) fn reload_from_disk(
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
            move |workspace, done, cx| match done {
                Ok(done) => workspace.reload_finished(done, cx),
                Err(failure) => {
                    workspace.reload_job_failed(continuation, failure, cx);
                }
            },
        );
    }

    fn reload_job_failed(
        &mut self,
        continuation: SaveContinuation,
        failure: JobFailure,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.abort_continuation(continuation, cx);
        self.focus_active(cx);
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
            self.active.clear();
        }
    }

    pub(super) fn continue_after_save(
        &mut self,
        tab_id: TabId,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) {
        self.saving.cancel_auto(tab_id);
        self.saving.resume_auto(tab_id);
        match continuation {
            SaveContinuation::Manual => self.drain_pending_closes(cx),
            SaveContinuation::Auto => {
                self.saving.resume_auto(tab_id);
                self.drain_pending_closes(cx);
            }
            SaveContinuation::CloseTab => {
                self.request_close_tab_again(tab_id, cx);
            }
            SaveContinuation::QuitSave => self.continue_quit_saves(cx),
        }
        self.arm_timer(cx);
        cx.notify();
    }

    pub(super) fn abort_continuation(
        &mut self,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) {
        if matches!(continuation, SaveContinuation::QuitSave) {
            self.dialogs.stop_quit_saves();
        }
        self.hide_decision_dialog(cx);
        self.drain_pending_closes(cx);
        cx.notify();
    }
}
