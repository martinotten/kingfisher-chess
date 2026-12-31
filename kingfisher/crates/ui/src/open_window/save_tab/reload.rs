//! Reloading an open file from disk after a save decision.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin};
use kingfisher_app::save_game::SaveGameError;

use super::super::report_problems::{job_failure_problem, save_io_problem};
use super::super::{JobFailure, SaveContinuation, Workspace};
use crate::translate_text::Language;

struct ReloadDone {
    tab_id: TabId,
    continuation: SaveContinuation,
    result: Result<kingfisher_app::locate_game::OpenedGame, SaveGameError>,
}

impl Workspace {
    pub(in crate::open_window) fn reload_from_disk(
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
        let port = Arc::clone(&self.services.game.save_port);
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
            self.clear_panel_analysis();
        }
    }
}
