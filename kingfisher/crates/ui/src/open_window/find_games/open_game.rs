//! Loading one database game into a new, selected game tab.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::TabContent;
use kingfisher_app::edit_game::{DatabasePlace, EditedGame};
use kingfisher_app::find_games::{GameId, LoadGameRequest};
use kingfisher_app::run_jobs::Cancel;

use super::super::{JobFailure, Workspace};
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn open_find_game(&mut self, id: GameId, cx: &mut Context<Self>) {
        let Some(state) = self.find_state() else {
            return;
        };
        let database = state.database().to_path_buf();
        if let Some(cancel) = self.databases.find.open_cancel.take() {
            cancel.cancel();
        }
        let cancel = Cancel::new();
        self.databases.find.open_cancel = Some(cancel.clone());
        let request = LoadGameRequest { database, id };
        let done_request = request.clone();
        let flow = Arc::clone(&self.databases.find.flow);
        self.spawn_job(
            cx,
            move || flow.load_game(&request, &cancel),
            move |workspace, result, cx| {
                workspace.finish_open_find_game(done_request, result, cx);
            },
        );
    }

    fn finish_open_find_game(
        &mut self,
        request: LoadGameRequest,
        result: Result<
            Result<
                kingfisher_domain::game_tree::GameTree,
                kingfisher_app::find_games::FindGamesError,
            >,
            JobFailure,
        >,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        self.databases.find.open_cancel = None;
        match result {
            Ok(Ok(tree)) => {
                self.open_database_game(request, tree, cx);
            }
            Ok(Err(error)) => {
                self.emit_problem(crate::find_games::error_problem(language, &error), cx);
            }
            Err(failure) => {
                self.emit_problem(
                    super::super::report_problems::job_failure_problem(language, failure),
                    cx,
                );
            }
        }
    }

    fn open_database_game(
        &mut self,
        request: LoadGameRequest,
        tree: kingfisher_domain::game_tree::GameTree,
        cx: &mut Context<Self>,
    ) {
        let place = DatabasePlace {
            path: request.database.clone(),
            game_id: request.id.0,
        };
        let game = EditedGame::from_database(tree, place);
        self.tabs.open_new(TabContent::game(game));
        self.sync_tabs(cx);
        self.schedule_session(cx);
        if self.pages.page() != super::super::Page::Board {
            self.show_page(super::super::Page::Board, cx);
        } else {
            self.refresh_active_view(cx);
        }
        self.focus_active(cx);
        self.set_explorer_database(Some(request.database), cx);
    }
}
