//! Adding the game of a tab to a PGN file that already holds games.

use std::path::PathBuf;

use gpui::Context;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::save_game::SaveRequest;

use super::report_problems::prompt_problem;
use super::{SaveContinuation, SaveTask, Workspace};
use crate::translate_text::{Language, tr};

impl Workspace {
    /// Asks for a PGN file and adds the shown game behind its last one.
    pub(super) fn ask_for_collection(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self.tabs.active().filter(|_| self.active_game_present()) else {
            return;
        };
        let title = tr!(Language::current(cx), "save.append.title");
        self.prompt_existing_paths(cx, title, move |workspace, result, cx| match result {
            Ok(paths) => {
                if let Some(path) = paths.into_iter().flatten().next() {
                    workspace.save_into_file(tab_id, path, cx);
                }
            }
            Err(error) => {
                workspace.emit_problem(prompt_problem(Language::current(cx), &error), cx);
            }
        });
    }

    fn save_into_file(&mut self, tab_id: TabId, path: PathBuf, cx: &mut Context<Self>) {
        let request = self.game_of(tab_id).map(|game| append_request(game, path));
        let Some(request) = request else {
            return;
        };
        let task = SaveTask {
            tab_id,
            request,
            continuation: SaveContinuation::Manual,
        };
        self.submit_request_save(task, cx);
    }
}

fn append_request(game: &EditedGame, path: PathBuf) -> SaveRequest {
    SaveRequest::append(path, game.pgn(), game.revision())
}
