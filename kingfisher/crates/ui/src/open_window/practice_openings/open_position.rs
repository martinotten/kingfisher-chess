//! Showing a repertoire position in its file, to add or change moves there.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::locate_game::OpenedGame;
use kingfisher_app::open_game::open_file;
use kingfisher_app::practice_openings::{PositionKey, game_with_position, node_with_position};

use super::super::Workspace;
use super::super::report_problems::{job_failure_problem, open_error_problem};
use super::PracticeLink;
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

impl Workspace {
    pub(super) fn open_repertoire_position(
        &mut self,
        link: &PracticeLink,
        position: PositionKey,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = link.lock().tab.flow().map(|flow| flow.path().to_path_buf()) else {
            return;
        };
        let reader = Arc::clone(&self.services.game.reader);
        let file = path.clone();
        self.spawn_job(
            cx,
            move || {
                let file = open_file(reader.as_ref(), &file)?;
                Ok(game_with_position(&file, &position).map(|game| (game, position)))
            },
            move |workspace, result, cx| {
                let language = Language::current(cx);
                let problem = match result {
                    Ok(Ok(Some((game, position)))) => {
                        workspace.show_repertoire_game(game, &position, cx);
                        return;
                    }
                    Ok(Ok(None)) => {
                        let name = path.to_string_lossy();
                        Problem::new(
                            tr_args!(language, "practice.position.missing", "name" => name),
                            tr!(language, "practice.position.missing_action"),
                        )
                    }
                    Ok(Err(error)) => open_error_problem(language, &error),
                    Err(failure) => job_failure_problem(language, failure),
                };
                workspace.emit_problem(problem, cx);
            },
        );
    }

    fn show_repertoire_game(
        &mut self,
        opened: OpenedGame,
        position: &PositionKey,
        cx: &mut Context<Self>,
    ) {
        let path = opened.place.path.clone();
        let mut game = EditedGame::from_opened(opened);
        select_position(&mut game, position);
        let selected = game.selected_path();
        let id = self.tabs.open(TabContent::game(game));
        self.select_in_open_tab(id, position, selected);
        self.show_tabs(cx);
        self.show_loaded_game(id, cx);
        self.reload_active_game_view(cx);
        self.on_position_changed(id, cx);
        self.start_check_tab(id, cx);
        self.record_recent(&path, cx);
    }

    /// The game may have been open before, with other moves or not yet loaded.
    fn select_in_open_tab(&mut self, id: TabId, position: &PositionKey, selected: Vec<usize>) {
        match self.tabs.tab_mut(id).map(|tab| tab.content_mut()) {
            Some(TabContent::Game(game)) => select_position(game, position),
            Some(TabContent::Pending(pending)) => {
                pending.selected = selected;
                pending.select_end = false;
            }
            _ => {}
        }
    }
}

fn select_position(game: &mut EditedGame, position: &PositionKey) {
    if let Some(node) = node_with_position(game.tree(), position) {
        let _ = game.go_to(node);
    }
}
