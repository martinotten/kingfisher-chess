//! File dialogs for puzzle databases, lists and new database targets.

use std::sync::Arc;

use gpui::Context;

use kingfisher_app::solve_puzzles::PuzzleAction;

use super::super::report_problems::prompt_problem;
use super::super::start_environment::NewPathPrompt;
use super::super::Workspace;
use super::{PuzzleLink, lock};

impl Workspace {
    pub(super) fn choose_puzzle_database(
        &mut self,
        link: &PuzzleLink,
        cx: &mut Context<Self>,
    ) {
        let language = crate::translate_text::Language::current(cx);
        let title = crate::translate_text::tr!(language, "solve.dialog.choose_database");
        let link = link.clone();
        self.prompt_existing_paths(cx, title, move |workspace, result, cx| {
            match result {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.into_iter().next() {
                        let closed = lock(&link.state).closed;
                        if !closed {
                            let now = link.now();
                            drop(workspace.apply_puzzle_action(
                                &link,
                                PuzzleAction::OpenDatabase(path),
                                now,
                                cx,
                            ));
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    let language = crate::translate_text::Language::current(cx);
                    workspace.emit_problem(prompt_problem(language, &error), cx);
                }
            }
        });
    }

    pub(super) fn choose_import_source(
        &mut self,
        link: &PuzzleLink,
        cx: &mut Context<Self>,
    ) {
        let language = crate::translate_text::Language::current(cx);
        let title = crate::translate_text::tr!(language, "import.dialog.choose_source");
        let link = link.clone();
        self.prompt_existing_paths(cx, title, move |workspace, result, cx| {
            match result {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.into_iter().next()
                        && let Some((_, view)) = link.view_entities()
                    {
                        view.update(cx, |view, cx| view.set_source(path, cx));
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    let language = crate::translate_text::Language::current(cx);
                    workspace.emit_problem(prompt_problem(language, &error), cx);
                }
            }
        });
    }

    pub(super) fn choose_import_target(
        &mut self,
        link: &PuzzleLink,
        cx: &mut Context<Self>,
    ) {
        let language = crate::translate_text::Language::current(cx);
        let title = crate::translate_text::tr!(language, "import.dialog.choose_target");
        let prompts = Arc::clone(&self.services.game.prompts);
        let data_dir = self.services.game.data_dir.clone();
        let prompt = NewPathPrompt {
            title,
            directory: &data_dir,
            suggested_name: Some("puzzles.duckdb"),
        };
        let future = prompts.prompt_for_new_path(&*cx, prompt);
        let link = link.clone();
        cx.spawn(async move |weak, cx| {
            let result = future.await;
            drop(weak.update(cx, |workspace, cx| {
                match result {
                    Ok(Some(path)) => {
                        if let Some((_, view)) = link.view_entities() {
                            view.update(cx, |view, cx| view.set_target(path, cx));
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let language = crate::translate_text::Language::current(cx);
                        workspace.emit_problem(prompt_problem(language, &error), cx);
                    }
                }
                workspace.focus_active(cx);
            }));
        })
        .detach();
    }
}
