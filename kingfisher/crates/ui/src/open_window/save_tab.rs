//! Manual saves, auto-save, reloads and decision dialogs.

mod reload;

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::GameOrigin;
use kingfisher_app::save_game::{SaveGameError, SaveOutcome, SaveRequest};

use super::arrange_workspace::{WaitingSave, WaitingSaveKind};
use super::insert_game::Insertion;
use super::report_problems::{job_failure_problem, prompt_problem, save_io_problem};
use super::{JobFailure, SaveContinuation, SaveQuestion, SaveTask, Workspace};
use crate::translate_text::Language;

#[derive(Clone, Copy)]
pub(super) struct SaveStart {
    pub(super) tab_id: TabId,
    pub(super) force_save_as: bool,
    pub(super) continuation: SaveContinuation,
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

struct SaveFailure {
    tab_id: TabId,
    continuation: SaveContinuation,
    path: std::path::PathBuf,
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
            ws.begin_save(
                SaveStart {
                    tab_id,
                    force_save_as: save_as,
                    continuation: SaveContinuation::Manual,
                },
                cx,
            );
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

    pub(super) fn start_manual_save(&mut self, task: SaveTask, cx: &mut Context<Self>) {
        let SaveTask {
            tab_id,
            request,
            continuation,
        } = task;
        let path = request.path().to_path_buf();
        self.saving.begin_saving(tab_id);
        self.files.begin_save(&path);
        let service = Arc::clone(&self.services.game.save_service);
        let port = Arc::clone(&self.services.game.save_port);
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
                        path,
                    };
                    workspace.save_job_failed(&failed, failure, cx);
                }
            },
        );
    }

    pub(super) fn submit_request_save(&mut self, task: SaveTask, cx: &mut Context<Self>) {
        if self.files.save_blocked(task.request.path()) {
            self.saving.queue_waiting(WaitingSave {
                tab_id: task.tab_id,
                continuation: task.continuation,
                kind: WaitingSaveKind::Request(task.request),
            });
            self.arm_timer(cx);
            return;
        }
        self.start_manual_save(task, cx);
    }

    fn save_job_failed(
        &mut self,
        failed: &SaveFailure,
        failure: JobFailure,
        cx: &mut Context<Self>,
    ) {
        self.saving.finish_saving(failed.tab_id);
        self.files.finish_save_path(&failed.path);
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.abort_continuation(failed.continuation, cx);
        self.continue_file_changes(cx);
        self.drain_pending_closes(cx);
    }

    fn save_finished(&mut self, finished: FinishedSave, cx: &mut Context<Self>) {
        let FinishedSave {
            tab_id,
            continuation,
            done,
        } = finished;
        self.saving.finish_saving(tab_id);
        let path = done.request.path().to_path_buf();
        self.files.finish_save_path(&path);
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
            }
        }
        self.continue_file_changes(cx);
        self.drain_pending_closes(cx);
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

    pub(super) fn begin_save(&mut self, start: SaveStart, cx: &mut Context<Self>) {
        let SaveStart {
            tab_id,
            force_save_as,
            continuation,
        } = start;
        if !force_save_as && self.saving.inserting.contains(&tab_id) {
            self.saving.queue_waiting(WaitingSave {
                tab_id,
                continuation,
                kind: WaitingSaveKind::InPlace,
            });
            return;
        }
        if !force_save_as && self.save_into_origin(tab_id, continuation, cx) {
            return;
        }
        if !force_save_as && let Some(request) = self.build_in_place_request(tab_id) {
            if self.files.save_blocked(request.path()) {
                self.saving.queue_waiting(WaitingSave {
                    tab_id,
                    continuation,
                    kind: WaitingSaveKind::InPlace,
                });
                self.arm_timer(cx);
                return;
            }
            self.start_manual_save(
                SaveTask {
                    tab_id,
                    request,
                    continuation,
                },
                cx,
            );
            return;
        }
        self.prompt_save_as(tab_id, continuation, cx);
    }

    fn prompt_save_as(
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
                    workspace.submit_request_save(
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

    pub(super) fn resume_waiting_saves(&mut self, cx: &mut Context<Self>) {
        if self.saving.waiting_saves.is_empty() {
            return;
        }
        let waiting = self.saving.take_waiting_saves();
        for save in waiting {
            if self.tabs.tab(save.tab_id).is_none() {
                continue;
            }
            let WaitingSave {
                tab_id,
                continuation,
                ref kind,
            } = save;
            let request = match kind {
                WaitingSaveKind::InPlace => {
                    let start = SaveStart {
                        tab_id,
                        force_save_as: false,
                        continuation,
                    };
                    self.begin_save(start, cx);
                    continue;
                }
                WaitingSaveKind::Database(database) => {
                    let insertion = Insertion {
                        tab_id,
                        database: database.clone(),
                        replaces: None,
                        continuation,
                    };
                    self.insert_game(insertion, cx);
                    continue;
                }
                WaitingSaveKind::Request(request) => request.clone(),
            };
            if self.files.save_blocked(request.path()) {
                self.saving.queue_waiting(save);
                continue;
            }
            self.start_manual_save(
                SaveTask {
                    tab_id: save.tab_id,
                    request,
                    continuation: save.continuation,
                },
                cx,
            );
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
        self.drain_pending_closes(cx);
        cx.notify();
    }
}
