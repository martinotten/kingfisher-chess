//! Opening games from a pasted text or link.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Context, Entity};
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::paste_game::{GameLink, PasteError, Pasted, read_pasted};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::GameTree;

use super::Workspace;
use super::report_problems::job_failure_problem;
use super::request_online::wait_for;
use super::show_overlay::Overlay;
use crate::paste_game::{PasteEvent, PasteGameView};
use crate::translate_text::Language;

/// The open dialog; dropping it stops asking for its game.
pub(super) struct PasteState {
    pub(super) view: Entity<PasteGameView>,
    asking: Cancel,
}

impl Drop for PasteState {
    fn drop(&mut self) {
        self.asking.cancel();
    }
}

impl Workspace {
    /// Asks the server for the game at `link`, in the dialog for games as text.
    pub(super) fn open_linked_game(&mut self, link: &str, cx: &mut Context<Self>) {
        self.ask_for_pasted_game(cx);
        if let Some(Overlay::Paste(state)) = &self.overlay {
            state.view.update(cx, |view, cx| view.open_text(link, cx));
        }
    }

    pub(super) fn ask_for_pasted_game(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let handler = move |event, cx: &mut gpui::App| {
            super::start_workspace::defer_update(cx, weak.clone(), move |workspace, cx| {
                workspace.on_paste_event(event, cx);
            });
        };
        let view = cx.new(|cx| PasteGameView::new(handler, cx));
        let asking = Cancel::new();
        self.show_overlay(Overlay::Paste(PasteState { view, asking }), cx);
    }

    fn on_paste_event(&mut self, event: PasteEvent, cx: &mut Context<Self>) {
        let Some(Overlay::Paste(state)) = &self.overlay else {
            return;
        };
        let PasteEvent::Open(text) = event else {
            self.close_overlay(cx);
            self.drain_pending_closes(cx);
            return;
        };
        let asking = state.asking.clone();
        let read = move || read_pasted(&text);
        self.spawn_job(cx, read, move |workspace, pasted, cx| match pasted {
            Ok(Ok(Pasted::Games(games))) => workspace.finish_pasting(&asking, Ok(games), cx),
            Ok(Ok(Pasted::Link(link))) => workspace.fetch_linked_game(link, asking, cx),
            Ok(Err(error)) => workspace.finish_pasting(&asking, Err(error), cx),
            Err(failure) => {
                workspace.close_overlay(cx);
                let problem = job_failure_problem(Language::current(cx), failure);
                workspace.emit_problem(problem, cx);
            }
        });
    }

    fn fetch_linked_game(&mut self, link: GameLink, asking: Cancel, cx: &mut Context<Self>) {
        let fetcher = Arc::clone(&self.services.online.games);
        let question = asking.clone();
        let answer = async move { fetcher.fetch(&link, &question).await };
        let take = move |workspace: &mut Self, game: Result<_, _>, cx: &mut Context<Self>| {
            workspace.finish_pasting(&asking, game.map(|tree| vec![tree]), cx);
        };
        wait_for(Duration::ZERO, answer, take, cx).detach();
    }

    /// Opens the games, unless the dialog that asked for them is gone.
    fn finish_pasting(
        &mut self,
        asking: &Cancel,
        games: Result<Vec<GameTree>, PasteError>,
        cx: &mut Context<Self>,
    ) {
        let Some(Overlay::Paste(state)) = &self.overlay else {
            return;
        };
        if asking.is_cancelled() {
            return;
        }
        let mut games = match games {
            Ok(games) => games,
            Err(error) => {
                return state.view.update(cx, |view, cx| view.refuse(&error, cx));
            }
        };
        self.close_overlay(cx);
        if games.len() > 1 {
            self.choose_from_text(games, cx);
        } else if let Some(tree) = games.pop() {
            self.run_route(cx, |workspace, cx| {
                workspace.open_game_tab(EditedGame::from_tree(tree), cx);
            });
        }
    }
}
