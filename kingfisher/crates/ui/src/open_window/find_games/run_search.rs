//! Runs the game search of the open database.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::find_games::{FindGamesError, FindGamesRequest, FindGamesUpdate};
use kingfisher_app::run_jobs::Cancel;

use crate::open_window::report_problems::job_failure_problem;
use crate::open_window::show_databases::forward_updates;
use crate::open_window::{JobFailure, Workspace};
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn load_more_find_games(&mut self, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let Some((generation, request)) = state.begin_next_games_page() else {
            return;
        };
        self.replace_find_state(state, cx);
        self.spawn_find_games(generation, request, cx);
    }

    pub(super) fn start_find_search(&mut self, request: FindGamesRequest, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let (generation, request) = state.begin_games(request);
        self.replace_find_state(state, cx);
        self.spawn_find_games(generation, request, cx);
    }

    fn spawn_find_games(
        &mut self,
        generation: u64,
        request: FindGamesRequest,
        cx: &mut Context<Self>,
    ) {
        if let Some(cancel) = self.databases.find.games_cancel.take() {
            cancel.cancel();
        }
        let cancel = Cancel::new();
        self.databases.find.games_cancel = Some(cancel.clone());
        let visit = self.databases.find.visit;
        let flow = Arc::clone(&self.databases.find.flow);
        let (sender, receiver) = futures_channel::mpsc::unbounded();
        forward_updates(cx, receiver, move |workspace, update, cx| {
            if workspace.databases.find.visit == visit {
                workspace.apply_find_games_update(generation, update, cx);
            }
        });
        self.spawn_job(
            cx,
            move || {
                let result = flow.search(&request, &cancel, &mut |event| {
                    drop(sender.unbounded_send(FindGamesUpdate::from(event)));
                });
                drop(sender.unbounded_send(FindGamesUpdate::Finished(result)));
            },
            move |workspace, result, cx| {
                if let Err(failure) = result
                    && workspace.databases.find.visit == visit
                {
                    workspace.find_games_job_failed(generation, failure, cx);
                }
            },
        );
    }

    fn apply_find_games_update(
        &mut self,
        generation: u64,
        update: FindGamesUpdate,
        cx: &mut Context<Self>,
    ) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        if state.apply_games_update(generation, update) {
            self.replace_find_state(state, cx);
        }
    }

    fn find_games_job_failed(
        &mut self,
        generation: u64,
        failure: JobFailure,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.apply_find_games_update(
            generation,
            FindGamesUpdate::Finished(Err(FindGamesError::Cancelled)),
            cx,
        );
    }
}
