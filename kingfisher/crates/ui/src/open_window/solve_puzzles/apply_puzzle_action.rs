//! Applying puzzle actions, running their jobs and feeding results back.

use std::sync::Arc;
use std::time::Duration;

use gpui::Context;

use kingfisher_app::import_puzzles::{
    ImportAction, ImportEffect, ImportRequest, ImportUpdate,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleEffect};

use super::super::report_problems::job_failure_problem;
use super::super::{JobFailure, Workspace};
use super::PuzzleLink;
use crate::import_puzzles::ImportPuzzlesView;
use crate::solve_puzzles::{PuzzleUpdate, SolvePuzzlesView};
use crate::translate_text::Language;

impl PuzzleLink {
    pub(super) fn reload_solve(&self, cx: &mut gpui::App) {
        let Some(weak) = self.solve_view.borrow().clone() else {
            return;
        };
        if let Some(view) = weak.upgrade() {
            view.update(cx, |view, cx| view.reload(cx));
        }
    }

    pub(super) fn reload_import(&self, cx: &mut gpui::App) {
        let Some(weak) = self.import_view.borrow().clone() else {
            return;
        };
        if let Some(view) = weak.upgrade() {
            view.update(cx, |view, cx| view.reload(cx));
        }
    }

    pub(super) fn visible_solve(&self) -> bool {
        let state = super::lock(&self.state);
        !state.closed && state.visible && state.screen == super::PuzzleScreen::Solve
    }

    pub(super) fn visible_import(&self) -> bool {
        let state = super::lock(&self.state);
        !state.closed && state.visible && state.screen == super::PuzzleScreen::Import
    }

    pub(super) fn view_entities(&self) -> Option<(gpui::Entity<SolvePuzzlesView>, gpui::Entity<ImportPuzzlesView>)> {
        let solve = self.solve_view.borrow().clone()?.upgrade()?;
        let import = self.import_view.borrow().clone()?.upgrade()?;
        Some((solve, import))
    }
}

impl Workspace {
    pub(super) fn apply_puzzle_action(
        &mut self,
        link: &PuzzleLink,
        action: PuzzleAction,
        now: Duration,
        cx: &mut Context<Self>,
    ) -> Option<PuzzleUpdate> {
        let (effects, snapshot, open_game) = super::lock_apply_puzzle(link, action, now)?;
        let visible = link.visible_solve();
        self.run_puzzle_effects(link, effects, cx);
        if visible {
            let weak = cx.weak_entity();
            let view_link = link.clone();
            cx.defer(move |cx| {
                drop(weak.update(cx, |_, cx| view_link.reload_solve(cx)));
            });
        }
        self.arm_timer(cx);
        Some(PuzzleUpdate { snapshot, open_game })
    }

    pub(super) fn apply_import_action(
        &mut self,
        link: &PuzzleLink,
        action: ImportAction,
        now: Duration,
        cx: &mut Context<Self>,
    ) -> Option<Arc<kingfisher_app::import_puzzles::ImportSnapshot>> {
        let (snapshot, effects) = super::lock_apply_import(link, action, now)?;
        let visible = link.visible_import();
        self.run_import_effects(link, effects, cx);
        if visible {
            let weak = cx.weak_entity();
            let view_link = link.clone();
            cx.defer(move |cx| {
                drop(weak.update(cx, |_, cx| view_link.reload_import(cx)));
            });
        }
        Some(snapshot)
    }

    pub(super) fn puzzle_job_failed(&mut self, failure: JobFailure, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
    }

    pub(super) fn run_puzzle_effects(
        &mut self,
        link: &PuzzleLink,
        effects: Vec<PuzzleEffect>,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            match effect {
                PuzzleEffect::Open(request) => self.spawn_open(link, request, cx),
                PuzzleEffect::Next(request) => self.spawn_next(link, request, cx),
                PuzzleEffect::Delete(request) => self.spawn_delete(link, request, cx),
                PuzzleEffect::Write(request) => self.spawn_write(link, request, cx),
                PuzzleEffect::SaveSettings(request) => self.spawn_settings(link, request, cx),
                PuzzleEffect::OpenGame { .. } => {}
            }
        }
    }

    fn spawn_open(
        &mut self,
        link: &PuzzleLink,
        request: kingfisher_app::solve_puzzles::OpenPuzzleRequest,
        cx: &mut Context<Self>,
    ) {
        let job_link = link.clone();
        self.spawn_job(
            cx,
            move || {
                let cancel = Cancel::new();
                request.run(&cancel)
            },
            move |workspace, result, cx| match result {
                Ok(result) => {
                    let now = job_link.now();
                    drop(workspace.apply_puzzle_action(
                        &job_link,
                        PuzzleAction::OpenResult(Box::new(result)),
                        now,
                        cx,
                    ));
                }
                Err(failure) => workspace.puzzle_job_failed(failure, cx),
            },
        );
    }

    fn spawn_next(
        &mut self,
        link: &PuzzleLink,
        request: kingfisher_app::solve_puzzles::NextPuzzleRequest,
        cx: &mut Context<Self>,
    ) {
        let job_link = link.clone();
        self.spawn_job(
            cx,
            move || {
                let cancel = Cancel::new();
                request.run(&cancel)
            },
            move |workspace, result, cx| match result {
                Ok(result) => {
                    let now = job_link.now();
                    drop(workspace.apply_puzzle_action(
                        &job_link,
                        PuzzleAction::NextResult(Box::new(result)),
                        now,
                        cx,
                    ));
                }
                Err(failure) => workspace.puzzle_job_failed(failure, cx),
            },
        );
    }

    fn spawn_delete(
        &mut self,
        link: &PuzzleLink,
        request: kingfisher_app::solve_puzzles::DeletePuzzleRequest,
        cx: &mut Context<Self>,
    ) {
        let job_link = link.clone();
        self.spawn_job(
            cx,
            move || {
                let cancel = Cancel::new();
                request.run(&cancel)
            },
            move |workspace, result, cx| match result {
                Ok(result) => {
                    let now = job_link.now();
                    drop(workspace.apply_puzzle_action(
                        &job_link,
                        PuzzleAction::DeleteResult(result),
                        now,
                        cx,
                    ));
                }
                Err(failure) => workspace.puzzle_job_failed(failure, cx),
            },
        );
    }

    fn spawn_write(
        &mut self,
        link: &PuzzleLink,
        request: kingfisher_app::solve_puzzles::SessionWriteRequest,
        cx: &mut Context<Self>,
    ) {
        let job_link = link.clone();
        self.spawn_job(
            cx,
            move || request.run(),
            move |workspace, result, cx| match result {
                Ok(result) => {
                    let now = job_link.now();
                    drop(workspace.apply_puzzle_action(
                        &job_link,
                        PuzzleAction::WriteResult(result),
                        now,
                        cx,
                    ));
                }
                Err(failure) => workspace.puzzle_job_failed(failure, cx),
            },
        );
    }

    fn spawn_settings(
        &mut self,
        link: &PuzzleLink,
        request: kingfisher_app::solve_puzzles::SettingsSaveRequest,
        cx: &mut Context<Self>,
    ) {
        let job_link = link.clone();
        self.spawn_job(
            cx,
            move || request.run(),
            move |workspace, result, cx| match result {
                Ok(result) => {
                    let now = job_link.now();
                    drop(workspace.apply_puzzle_action(
                        &job_link,
                        PuzzleAction::SettingsSaveResult(result),
                        now,
                        cx,
                    ));
                }
                Err(failure) => workspace.puzzle_job_failed(failure, cx),
            },
        );
    }

    fn run_import_effects(
        &mut self,
        link: &PuzzleLink,
        effects: Vec<ImportEffect>,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            match effect {
                ImportEffect::Start { job, request } => self.spawn_import(link, job, request, cx),
                ImportEffect::OpenDatabase(path) => {
                    let now = link.now();
                    drop(self.apply_puzzle_action(
                        link,
                        PuzzleAction::OpenDatabase(path),
                        now,
                        cx,
                    ));
                }
            }
        }
    }

    fn spawn_import(
        &mut self,
        link: &PuzzleLink,
        job: u64,
        request: ImportRequest,
        cx: &mut Context<Self>,
    ) {
        let started = {
            let mut state = super::lock(&link.state);
            link.runtime.begin_import(&mut state.import, job, request)
        };
        match started {
            Ok(mut updates) => {
                let job_link = link.clone();
                cx.spawn(async move |_, cx| {
                    while let Some(update) = updates.next().await {
                        let action = ImportAction::Update { job, update };
                        let now = job_link.now();
                        let weak = job_link.workspace.clone();
                        let applied = weak
                            .update(cx, |workspace, cx| {
                                workspace.apply_import_action(&job_link, action, now, cx)
                            })
                            .ok()
                            .flatten();
                        if applied.is_none() {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(error) => {
                let update = ImportUpdate::Finished(Err(error));
                let now = link.now();
                drop(self.apply_import_action(
                    link,
                    ImportAction::Update { job, update },
                    now,
                    cx,
                ));
            }
        }
    }
}
