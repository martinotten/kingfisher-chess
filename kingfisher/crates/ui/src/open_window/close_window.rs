//! Closing tabs, quitting, session flush and close decision routing.

use gpui::{Context, Focusable, Window};
use kingfisher_app::arrange_tabs::{CloseOutcome, PendingGame, TabContent, TabId};
use kingfisher_app::locate_game::TabIssue;
use kingfisher_app::save_game::SaveRequest;

use super::navigate_window::tab_display_name;
use super::report_problems::{job_failure_problem, prompt_problem};
use super::{DialogState, JobFailure, PendingClose, SaveContinuation, SaveTask, Workspace};
use crate::save_game::{close_tab_spec, quit_spec, session_write_failed_spec};
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn request_close_tab(
        &mut self,
        tab_id: TabId,
        _focus: Option<TabId>,
        cx: &mut Context<Self>,
    ) {
        self.run_route(cx, |ws, cx| {
            if ws.tabs.tab(tab_id).is_none() {
                return;
            }
            if ws.saving.is_saving(tab_id) {
                ws.dialogs.push_pending_close(PendingClose::Tab(tab_id));
                cx.notify();
                return;
            }
            match ws.tabs.close(tab_id) {
                Ok(CloseOutcome::Closed(_)) => ws.after_tab_closed(tab_id, cx),
                Ok(CloseOutcome::NeedsDecision(_)) => ws.show_close_tab_dialog(tab_id, cx),
                Err(_) => {}
            }
        });
    }

    pub(super) fn request_close_tab_again(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.tabs.tab(tab_id).is_some() {
            self.request_close_tab(tab_id, Some(tab_id), cx);
        } else {
            self.drain_pending_closes(cx);
        }
    }

    fn after_tab_closed(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        self.saving.clear_tab(tab_id);
        self.activating.remove(&tab_id);
        self.active.clear_for(tab_id);
        self.sync_tabs(cx);
        self.schedule_session(cx);
        self.refresh_active_view(cx);
        self.focus_active(cx);
        cx.notify();
    }

    fn show_close_tab_dialog(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let title = tab_display_name(self, tab_id, language);
        let issue = self.tab_issue(tab_id);
        let spec = close_tab_spec(language, &title, issue.as_ref());
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(DialogState::CloseTab(tab_id));
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn tab_issue(&self, tab_id: TabId) -> Option<TabIssue> {
        let tab = self.tabs.tab(tab_id)?;
        match tab.content() {
            TabContent::Game(game) => game.file_issue().cloned(),
            TabContent::Pending(PendingGame { issue, .. }) => issue.clone(),
            TabContent::Start => None,
        }
    }

    fn handle_close_choice(&mut self, tab_id: TabId, choice: &str, cx: &mut Context<Self>) {
        self.hide_decision_dialog(cx);
        match choice {
            "save" => self.begin_save_for_close(tab_id, SaveContinuation::CloseTab, cx),
            "discard" => {
                drop(self.tabs.close_discard(tab_id));
                self.after_tab_closed(tab_id, cx);
            }
            _ => self.focus_active(cx),
        }
        cx.notify();
    }

    pub(super) fn begin_save_for_close(
        &mut self,
        tab_id: TabId,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) {
        if let Some(request) = self.build_in_place_request(tab_id) {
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
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            if matches!(continuation, SaveContinuation::QuitSave) {
                self.dialogs.stop_quit_saves();
            }
            return;
        };
        let pgn = game.pgn();
        let revision = game.revision();
        self.prompt_new_path(cx, Some("game.pgn"), move |workspace, result, cx| {
            match result {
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
            }
            cx.notify();
        });
    }

    pub(super) fn handle_dialog_choice(&mut self, choice: &'static str, cx: &mut Context<Self>) {
        match self.dialogs.dialog.take() {
            Some(DialogState::Save(question)) => self.handle_save_choice(question, choice, cx),
            Some(DialogState::CloseTab(tab_id)) => self.handle_close_choice(tab_id, choice, cx),
            Some(DialogState::Quit { changed }) => self.handle_quit_choice(changed, choice, cx),
            Some(DialogState::SessionWriteFailed) => self.handle_session_failed_choice(choice, cx),
            None => {}
        }
    }

    fn handle_session_failed_choice(&mut self, choice: &'static str, cx: &mut Context<Self>) {
        self.hide_decision_dialog(cx);
        match choice {
            "quit_anyway" => self.close_window_handle(cx),
            "retry" => self.begin_quit_flush(cx),
            _ => {
                self.dialogs.flush_after_quit = false;
                self.schedule_session(cx);
                self.focus_active(cx);
            }
        }
        cx.notify();
    }

    fn handle_quit_choice(&mut self, changed: Vec<TabId>, choice: &str, cx: &mut Context<Self>) {
        self.hide_decision_dialog(cx);
        match choice {
            "save_all" => {
                self.dialogs.quit_queue = changed.into_iter().collect();
                self.dialogs.quit_running = true;
                self.continue_quit_saves(cx);
            }
            "discard_all" => {
                self.discard_changed_tabs(changed, cx);
                self.begin_quit_flush(cx);
            }
            _ => self.focus_active(cx),
        }
        cx.notify();
    }

    fn discard_changed_tabs(&mut self, changed: Vec<TabId>, cx: &mut Context<Self>) {
        for tab_id in changed {
            drop(self.tabs.close_discard(tab_id));
            self.saving.clear_tab(tab_id);
        }
        self.sync_tabs(cx);
        self.schedule_session(cx);
        self.refresh_active_view(cx);
    }

    pub(super) fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.window_handle = Some(window.window_handle());
        if self.try_quit(cx) {
            return false;
        }
        let focus = self.decision_dialog.read(cx).focus_handle(cx);
        if self.decision_dialog.read(cx).is_visible() {
            window.focus(&focus, cx);
        }
        false
    }

    pub(super) fn begin_quit(&mut self, cx: &mut Context<Self>) {
        let _ = self.try_quit(cx);
    }

    fn try_quit(&mut self, cx: &mut Context<Self>) -> bool {
        self.run_route(cx, |ws, cx| {
            if ws.saving.any_saving() {
                ws.dialogs.push_pending_close(PendingClose::Quit);
                cx.notify();
                return false;
            }
            if ws.tabs.needs_decision() {
                ws.show_quit_dialog(cx);
                return false;
            }
            ws.begin_quit_flush(cx);
            true
        })
    }

    fn show_quit_dialog(&mut self, cx: &mut Context<Self>) {
        let changed: Vec<TabId> = self
            .tabs
            .tabs()
            .iter()
            .filter(|tab| tab.needs_decision())
            .map(|tab| tab.id())
            .collect();
        let has_issue = changed.iter().any(|id| self.tab_issue(*id).is_some());
        let language = Language::current(cx);
        let spec = quit_spec(language, changed.len(), has_issue);
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(DialogState::Quit { changed });
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn continue_quit_saves(&mut self, cx: &mut Context<Self>) {
        if !self.dialogs.quit_running {
            return;
        }
        while let Some(tab_id) = self.dialogs.quit_queue.pop_front() {
            let Some(tab) = self.tabs.tab(tab_id) else {
                continue;
            };
            if !tab.needs_decision() {
                continue;
            }
            if tab.content().as_pending().is_some() {
                continue;
            }
            self.begin_save_for_close(tab_id, SaveContinuation::QuitSave, cx);
            return;
        }
        self.dialogs.quit_running = false;
        if !self.saving.any_saving() {
            self.begin_quit_flush(cx);
        }
    }

    fn begin_quit_flush(&mut self, cx: &mut Context<Self>) {
        let request = match self.session.take_flush_request(&self.tabs) {
            Ok(request) => request,
            Err(error) => {
                self.show_session_write_failed(&error.to_string(), cx);
                return;
            }
        };
        self.dialogs.flush_after_quit = true;
        let port = std::sync::Arc::clone(&self.services.session_port);
        self.spawn_job(
            cx,
            move || request.run(port.as_ref()),
            |workspace, result, cx| match result {
                Ok(result) => workspace.flush_finished(result, cx),
                Err(failure) => {
                    let detail = job_detail_problem(workspace, failure, cx);
                    workspace.show_session_write_failed(&detail, cx);
                }
            },
        );
    }

    fn show_session_write_failed(&mut self, detail: &str, cx: &mut Context<Self>) {
        self.dialogs.flush_after_quit = false;
        self.session.abandon_in_flight();
        let language = Language::current(cx);
        let spec = session_write_failed_spec(language, detail);
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(DialogState::SessionWriteFailed);
        self.focus_active(cx);
        cx.notify();
    }

    fn flush_finished(
        &mut self,
        result: kingfisher_app::restore_session::SessionWriteResult,
        cx: &mut Context<Self>,
    ) {
        let now = self.services.now();
        let failure = result.error().map(ToString::to_string);
        drop(self.session.take_write_result(result, now));
        self.dialogs.flush_after_quit = false;
        if let Some(detail) = failure {
            self.show_session_write_failed(&detail, cx);
            return;
        }
        self.close_window_handle(cx);
    }

    fn close_window_handle(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.window_handle {
            drop(handle.update(cx, |_, window, _| window.remove_window()));
        }
    }

    fn close_pending_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.tabs.tab(tab_id).is_some() {
            self.request_close_tab(tab_id, Some(tab_id), cx);
        }
    }

    pub(super) fn drain_pending_closes(&mut self, cx: &mut Context<Self>) {
        if !self
            .dialogs
            .can_drain(self.saving.any_saving(), self.chooser.is_some())
        {
            return;
        }
        while let Some(pending) = self.dialogs.pending_closes.pop_front() {
            match pending {
                PendingClose::Tab(tab_id) => self.close_pending_tab(tab_id, cx),
                PendingClose::Quit => {
                    let _ = self.try_quit(cx);
                    return;
                }
            }
            if !self
                .dialogs
                .can_drain(self.saving.any_saving(), self.chooser.is_some())
            {
                return;
            }
        }
    }
}

fn job_detail_problem(
    workspace: &mut Workspace,
    failure: JobFailure,
    cx: &mut Context<Workspace>,
) -> String {
    let language = Language::current(cx);
    let problem = job_failure_problem(language, failure);
    let detail = problem.message.clone();
    workspace.emit_problem(problem, cx);
    detail
}
