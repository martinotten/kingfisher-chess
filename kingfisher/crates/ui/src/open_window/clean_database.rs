//! Deleting database games and cleaning up files after a question.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::clean_database::CleanDatabaseError;
use kingfisher_app::find_games::{FindGamesError, GameId};
use kingfisher_app::run_jobs::Cancel;

use super::{DeleteGames, DialogState, Workspace};
use crate::clean_database::error_problem;
use crate::save_game::{DialogSpec, clean_database_spec, delete_game_spec, delete_games_spec};
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn ask_clean_database(&mut self, database: PathBuf, cx: &mut Context<Self>) {
        let title = self.databases.browse.state.catalog.title_of(&database);
        let spec = clean_database_spec(Language::current(cx), &title);
        self.ask_about_database(spec, DialogState::CleanDatabase(database), cx);
    }

    pub(super) fn ask_delete_game(&mut self, id: GameId, cx: &mut Context<Self>) {
        let Some(state) = self.find_state() else {
            return;
        };
        let Some(row) = state.rows().find(|row| row.id == id) else {
            return;
        };
        let white = row.white.as_deref().unwrap_or("?");
        let black = row.black.as_deref().unwrap_or("?");
        let spec = delete_game_spec(Language::current(cx), white, black);
        let database = state.database().to_path_buf();
        self.ask_about_database(
            spec,
            DialogState::DeleteGames(DeleteGames {
                database,
                games: vec![id],
            }),
            cx,
        );
    }

    /// Counts what the shown search finds and asks before all of it is deleted.
    pub(super) fn ask_delete_found(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.find_state() else {
            return;
        };
        if !state.is_filtered() {
            return;
        }
        let search = state.request().clone();
        let database = search.database.clone();
        let flow = Arc::clone(&self.databases.find.flow);
        self.spawn_job(
            cx,
            move || flow.collect(&search, &Cancel::new()),
            move |workspace, result, cx| match workspace.finished_job(
                result,
                FindGamesError::Cancelled,
                cx,
            ) {
                Ok(games) => workspace.ask_delete_games(DeleteGames { database, games }, cx),
                Err(FindGamesError::Cancelled) => {}
                Err(error) => {
                    let language = Language::current(cx);
                    let problem = crate::find_games::error_problem(language, &error);
                    workspace.emit_problem(problem, cx);
                }
            },
        );
    }

    fn ask_delete_games(&mut self, chosen: DeleteGames, cx: &mut Context<Self>) {
        if chosen.games.is_empty() || self.dialogs.dialog.is_some() {
            return;
        }
        let catalog = &self.databases.browse.state.catalog;
        let title = catalog.title_of(&chosen.database);
        let count = chosen.games.len() as u64;
        let spec = delete_games_spec(Language::current(cx), count, &title);
        self.ask_about_database(spec, DialogState::DeleteGames(chosen), cx);
    }

    fn ask_about_database(
        &mut self,
        spec: DialogSpec,
        question: DialogState,
        cx: &mut Context<Self>,
    ) {
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(question);
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn handle_clean_choice(
        &mut self,
        database: &Path,
        choice: &str,
        cx: &mut Context<Self>,
    ) {
        self.hide_decision_dialog(cx);
        if choice == "clean" {
            self.start_cleaning(database, cx);
        }
        self.focus_active(cx);
        cx.notify();
    }

    fn start_cleaning(&mut self, database: &Path, cx: &mut Context<Self>) {
        let Some(cancel) = self.databases.browse.state.clean.begin(database) else {
            return;
        };
        // Reading the old file would keep it from being replaced.
        self.cancel_find_jobs();
        self.cancel_explorer_job();
        self.publish_databases(cx);
        let port = Arc::clone(&self.databases.clean);
        let path = database.to_path_buf();
        let cleaned = path.clone();
        self.spawn_job(
            cx,
            move || port.clean_up(&path, &cancel),
            move |workspace, result, cx| {
                let result = workspace.finished_job(result, CleanDatabaseError::Cancelled, cx);
                workspace.databases.browse.state.clean.finish(result);
                workspace.database_changed(&cleaned, cx);
                workspace.refresh_catalogue(cx);
                workspace.database_job_ended(cx);
            },
        );
    }

    pub(super) fn end_cleaning(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.databases.browse.state.clean;
        state.cancel();
        state.dismiss();
        self.publish_databases(cx);
    }

    pub(super) fn handle_delete_choice(
        &mut self,
        chosen: DeleteGames,
        choice: &str,
        cx: &mut Context<Self>,
    ) {
        self.hide_decision_dialog(cx);
        if choice == "delete_game" {
            self.delete_games(chosen, cx);
        }
        self.focus_active(cx);
        cx.notify();
    }

    fn delete_games(&mut self, chosen: DeleteGames, cx: &mut Context<Self>) {
        let port = Arc::clone(&self.databases.clean);
        let DeleteGames { database, games } = chosen;
        let path = database.clone();
        let numbers: Vec<_> = games.iter().map(|game| game.0).collect();
        self.spawn_job(
            cx,
            move || port.delete_games(&path, &numbers),
            move |workspace, result, cx| match workspace.finished_job(
                result,
                CleanDatabaseError::Cancelled,
                cx,
            ) {
                Ok(_) => workspace.games_deleted(&database, &games, cx),
                Err(CleanDatabaseError::Cancelled) => {}
                Err(error) => {
                    let problem = error_problem(Language::current(cx), &error);
                    workspace.emit_problem(problem, cx);
                }
            },
        );
    }

    fn games_deleted(&mut self, database: &Path, games: &[GameId], cx: &mut Context<Self>) {
        if let [id] = games {
            self.take_from_list(database, *id, cx);
        } else {
            self.renew_find_games(database, cx);
        }
        self.explored_database_changed(database, cx);
        self.refresh_catalogue(cx);
    }

    /// Takes the game out of the list, which keeps its place and selection.
    fn take_from_list(&mut self, database: &Path, id: GameId, cx: &mut Context<Self>) {
        if let Some(mut state) = self.find_state()
            && state.database() == database
            && state.remove_game(id)
        {
            self.replace_find_state(state, cx);
        }
    }
}
