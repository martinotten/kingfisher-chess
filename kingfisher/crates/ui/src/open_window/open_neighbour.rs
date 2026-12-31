//! Going to the previous or next game of an opened file.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin};
use kingfisher_app::locate_game::{FilePlace, OpenedGame};
use kingfisher_app::open_game::{Neighbour, OpenGameError, open_neighbour};

use super::report_problems::{job_failure_problem, open_error_problem};
use super::{JobFailure, Workspace};
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn open_neighbour(
        &mut self,
        tab_id: TabId,
        neighbour: Neighbour,
        cx: &mut Context<Self>,
    ) {
        self.run_route(cx, |workspace, cx| {
            let Some(place) = workspace.file_place(tab_id) else {
                return;
            };
            let reader = Arc::clone(&workspace.services.game.reader);
            let from = place.clone();
            workspace.spawn_job(
                cx,
                move || open_neighbour(reader.as_ref(), &place, neighbour),
                move |workspace, result, cx| {
                    workspace.finish_neighbour((tab_id, &from), result, cx);
                },
            );
        });
    }

    fn finish_neighbour(
        &mut self,
        from: (TabId, &FilePlace),
        result: Result<Result<Option<OpenedGame>, OpenGameError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        match result {
            Ok(Ok(Some(opened))) => self.show_neighbour(from, opened, cx),
            // The file ends here.
            Ok(Ok(None)) => {}
            Ok(Err(error)) => self.emit_problem(open_error_problem(language, &error), cx),
            Err(failure) => self.emit_problem(job_failure_problem(language, failure), cx),
        }
    }

    fn file_place(&self, tab_id: TabId) -> Option<FilePlace> {
        match self.tabs.tab(tab_id)?.content().origin()? {
            GameOrigin::File(place) => Some(place.clone()),
            GameOrigin::New | GameOrigin::Database(_) => None,
        }
    }

    /// Shows the game in the same tab. A game with unsaved work keeps its tab,
    /// and a game that is open already is shown where it is.
    fn show_neighbour(
        &mut self,
        (tab_id, from): (TabId, &FilePlace),
        opened: OpenedGame,
        cx: &mut Context<Self>,
    ) {
        let place = self.file_place(tab_id);
        let moved_on = place.is_none_or(|place| place.index != from.index);
        if moved_on || self.tabs.active() != Some(tab_id) {
            return;
        }
        let is_open = self.tabs.tabs().iter().any(|tab| {
            matches!(tab.content().origin(), Some(GameOrigin::File(open))
                if open.path == opened.place.path && open.index == opened.place.index)
        });
        let keeps_tab = self.saving.is_saving(tab_id)
            || self
                .tabs
                .tab(tab_id)
                .is_some_and(|tab| tab.needs_decision());
        if is_open || keeps_tab {
            self.open_loaded_game(opened, cx);
            return;
        }
        let game = TabContent::game(EditedGame::from_opened(opened));
        if self.tabs.replace_content(tab_id, game).is_ok() {
            // The old name described the old game.
            self.tabs.rename(tab_id, "");
            self.end_review(tab_id);
            self.saving.clear_tab(tab_id);
            self.clear_panel_for(tab_id);
            self.show_loaded_game(tab_id, cx);
        }
    }
}
