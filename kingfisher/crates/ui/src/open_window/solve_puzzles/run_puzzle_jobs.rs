//! Running puzzle work in the background and feeding the results back.

use gpui::Context;
use kingfisher_app::import_puzzles::{ImportAction, ImportEffect, ImportRequest, ImportUpdate};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleEffect};

use super::super::Workspace;
use super::super::report_problems::job_failure_problem;
use super::super::start_environment::ImportUpdates;
use super::PuzzleLink;
use crate::translate_text::Language;

struct ImportStart {
    job: u64,
    request: ImportRequest,
}

impl Workspace {
    pub(super) fn run_puzzle_effect(
        &mut self,
        link: &PuzzleLink,
        effect: PuzzleEffect,
        cx: &mut Context<Self>,
    ) {
        match effect {
            PuzzleEffect::Open(request) => self.spawn_puzzle_job(link, cx, move || {
                PuzzleAction::OpenResult(Box::new(request.run(&Cancel::new())))
            }),
            PuzzleEffect::Next(request) => self.spawn_puzzle_job(link, cx, move || {
                PuzzleAction::NextResult(Box::new(request.run(&Cancel::new())))
            }),
            PuzzleEffect::Delete(request) => self.spawn_puzzle_job(link, cx, move || {
                PuzzleAction::DeleteResult(request.run(&Cancel::new()))
            }),
            PuzzleEffect::Write(request) => {
                self.spawn_puzzle_job(link, cx, move || PuzzleAction::WriteResult(request.run()))
            }
            PuzzleEffect::SaveSettings(request) => self.spawn_puzzle_job(link, cx, move || {
                PuzzleAction::SettingsSaveResult(request.run())
            }),
            PuzzleEffect::OpenGame { .. } => {}
        }
    }

    /// Runs `job` in the background and applies the action it returns.
    fn spawn_puzzle_job(
        &mut self,
        link: &PuzzleLink,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> PuzzleAction + Send + 'static,
    ) {
        let link = link.clone();
        self.spawn_job(cx, job, move |workspace, result, cx| match result {
            Ok(action) => drop(workspace.apply_puzzle_action(&link, action, cx)),
            Err(failure) => {
                let problem = job_failure_problem(Language::current(cx), failure);
                workspace.emit_problem(problem, cx);
            }
        });
    }

    pub(super) fn run_import_effect(
        &mut self,
        link: &PuzzleLink,
        effect: ImportEffect,
        cx: &mut Context<Self>,
    ) {
        match effect {
            ImportEffect::Start { job, request } => {
                self.start_puzzle_import(link, ImportStart { job, request }, cx);
            }
            ImportEffect::OpenDatabase(path) => {
                if !link.is_solving() {
                    drop(self.apply_puzzle_action(link, PuzzleAction::OpenDatabase(path), cx));
                }
            }
        }
    }

    fn start_puzzle_import(
        &mut self,
        link: &PuzzleLink,
        start: ImportStart,
        cx: &mut Context<Self>,
    ) {
        let ImportStart { job, request } = start;
        let begun =
            self.services
                .puzzles
                .runtime
                .begin_import(&mut link.lock().import, job, request);
        match begun {
            Ok(updates) => follow_import(link.clone(), job, updates, cx),
            Err(error) => {
                let update = ImportUpdate::Finished(Err(error));
                drop(self.apply_import_action(link, ImportAction::Update { job, update }, cx));
            }
        }
    }
}

/// Applies every update of one import until it ends or its tab closes.
fn follow_import(
    link: PuzzleLink,
    job: u64,
    mut updates: Box<dyn ImportUpdates>,
    cx: &mut Context<Workspace>,
) {
    cx.spawn(async move |weak, cx| {
        while let Some(update) = updates.next().await {
            let action = ImportAction::Update { job, update };
            let applied = weak.update(cx, |workspace, cx| {
                workspace.apply_import_action(&link, action, cx)
            });
            if !matches!(applied, Ok(Some(_))) {
                break;
            }
        }
    })
    .detach();
}
