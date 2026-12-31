//! File dialogs for puzzle databases, lists and new database targets.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Context, Entity};
use kingfisher_app::solve_puzzles::PuzzleAction;

use super::super::Workspace;
use super::super::report_problems::prompt_problem;
use super::super::start_environment::{NewPathPrompt, PromptError};
use super::PuzzleLink;
use crate::import_puzzles::ImportPuzzlesView;
use crate::translate_text::{Language, tr};

impl Workspace {
    pub(super) fn choose_puzzle_database(&mut self, link: &PuzzleLink, cx: &mut Context<Self>) {
        let title = tr!(Language::current(cx), "solve.dialog.choose_database");
        let link = link.clone();
        self.prompt_existing_paths(cx, title, move |workspace, result, cx| {
            if let Some(path) = workspace.chosen_path(result.map(first_path), cx) {
                workspace.open_puzzle_database(&link, path, cx);
            }
        });
    }

    /// Opens `path` here, or shows the tab that already solves its puzzles.
    ///
    /// Two tabs on one database would overwrite each other's results.
    fn open_puzzle_database(&mut self, link: &PuzzleLink, path: PathBuf, cx: &mut Context<Self>) {
        match self.activity_using(&path) {
            Some(tab_id) if tab_id != link.tab_id => self.reveal_activity(tab_id, cx),
            _ => drop(self.apply_puzzle_action(link, PuzzleAction::OpenDatabase(path), cx)),
        }
    }

    pub(super) fn choose_import_source(
        &mut self,
        view: Entity<ImportPuzzlesView>,
        cx: &mut Context<Self>,
    ) {
        let title = tr!(Language::current(cx), "import.dialog.choose_source");
        self.prompt_existing_paths(cx, title, move |workspace, result, cx| {
            if let Some(path) = workspace.chosen_path(result.map(first_path), cx) {
                view.update(cx, |view, cx| view.set_source(path, cx));
            }
        });
    }

    pub(super) fn choose_import_target(
        &mut self,
        view: Entity<ImportPuzzlesView>,
        cx: &mut Context<Self>,
    ) {
        let prompts = Arc::clone(&self.services.game.prompts);
        let answer = prompts.prompt_for_new_path(
            &*cx,
            NewPathPrompt {
                title: tr!(Language::current(cx), "import.dialog.choose_target"),
                directory: &self.services.game.data_dir,
                suggested_name: Some("puzzles.duckdb"),
            },
        );
        cx.spawn(async move |weak, cx| {
            let result = answer.await;
            drop(weak.update(cx, |workspace, cx| {
                workspace.finish_import_target(&view, result, cx);
            }));
        })
        .detach();
    }

    fn finish_import_target(
        &mut self,
        view: &Entity<ImportPuzzlesView>,
        result: Result<Option<PathBuf>, PromptError>,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.chosen_path(result, cx) {
            view.update(cx, |view, cx| view.set_target(path, cx));
        }
        self.focus_active(cx);
    }

    /// The path the user chose; a failing dialog is reported.
    fn chosen_path(
        &mut self,
        result: Result<Option<PathBuf>, PromptError>,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        match result {
            Ok(path) => path,
            Err(error) => {
                self.emit_problem(prompt_problem(Language::current(cx), &error), cx);
                None
            }
        }
    }
}

fn first_path(paths: Option<Vec<PathBuf>>) -> Option<PathBuf> {
    paths?.into_iter().next()
}
