//! Rename and remove jobs that keep tabs, recent files and saves connected.

use std::sync::Arc;

use gpui::Context;

use super::super::report_problems::{browse_problem, job_failure_problem, store_write_problem};
use super::super::{JobFailure, Workspace};
use crate::translate_text::Language;

impl Workspace {
    pub(in crate::open_window) fn queue_file_change(
        &mut self,
        change: kingfisher_app::browse_files::FileChange,
        cx: &mut Context<Self>,
    ) {
        self.files.queue_change(change);
        self.continue_file_changes(cx);
    }

    pub(in crate::open_window) fn continue_file_changes(&mut self, cx: &mut Context<Self>) {
        if self.files.change_running() || self.dialogs.has_questions() {
            return;
        }
        let Some(change) = self.files.next_change().cloned() else {
            return;
        };
        if self.file_change_blocked(&change) {
            return;
        }
        drop(self.files.start_change());
        self.spawn_file_change(change, cx);
    }

    fn file_change_blocked(&self, change: &kingfisher_app::browse_files::FileChange) -> bool {
        let source = change.root().join(change.path().as_path());
        self.tabs.tabs().iter().any(|tab| {
            let path = match tab.content().origin() {
                Some(kingfisher_app::edit_game::GameOrigin::File(place)) => &place.path,
                _ => return false,
            };
            path.starts_with(&source) && self.saving.is_saving(tab.id())
        })
    }

    fn spawn_file_change(
        &mut self,
        change: kingfisher_app::browse_files::FileChange,
        cx: &mut Context<Self>,
    ) {
        let shelf = self.files.shelf();
        match change {
            kingfisher_app::browse_files::FileChange::Rename {
                root,
                path,
                name,
                folder,
            } => {
                let from = path.clone();
                self.spawn_job(
                    cx,
                    move || {
                        kingfisher_app::browse_files::rename_entry(
                            shelf.as_ref(),
                            path,
                            &name,
                            folder,
                        )
                        .map(|to| (from, to))
                    },
                    move |workspace, result, cx| {
                        workspace.files.finish_change();
                        workspace.files_renamed(&root, result, cx);
                        workspace.continue_file_changes(cx);
                    },
                );
            }
            kingfisher_app::browse_files::FileChange::Remove { root, path } => {
                let removed = root.join(path.as_path());
                self.spawn_job(
                    cx,
                    move || kingfisher_app::browse_files::remove_entry(shelf.as_ref(), &path),
                    move |workspace, result, cx| {
                        workspace.files.finish_change();
                        workspace.files_removed(&removed, result, cx);
                        workspace.continue_file_changes(cx);
                    },
                );
            }
        }
    }

    fn files_renamed(
        &mut self,
        root: &std::path::Path,
        result: Result<
            Result<
                (
                    kingfisher_app::browse_files::EntryPath,
                    kingfisher_app::browse_files::EntryPath,
                ),
                kingfisher_app::browse_files::BrowseError,
            >,
            JobFailure,
        >,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Ok((from, to))) => {
                let from_abs = root.join(from.as_path());
                let to_abs = root.join(to.as_path());
                self.tabs.rename_path(&from_abs, &to_abs);
                self.recent.rename_path(&from_abs, &to_abs);
                self.browse_view.update(cx, |view, cx| {
                    view.replace_path(&from, &to, cx);
                    view.close_dialog(cx);
                });
                self.sync_tabs(cx);
                self.sync_start_page(cx);
                self.schedule_session(cx);
                self.persist_recent_snapshot(cx);
                self.refresh_files(cx);
            }
            Ok(Err(error)) => self.file_operation_failed(&error, cx),
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
            }
        }
    }

    fn files_removed(
        &mut self,
        removed: &std::path::Path,
        result: Result<Result<(), kingfisher_app::browse_files::BrowseError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Ok(())) => {
                self.tabs.remove_path(removed);
                self.recent.mark_removed(removed);
                self.sync_tabs(cx);
                self.sync_start_page(cx);
                self.schedule_session(cx);
                self.browse_view
                    .update(cx, |view, cx| view.close_dialog(cx));
                self.refresh_files(cx);
            }
            Ok(Err(error)) => self.file_operation_failed(&error, cx),
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
            }
        }
    }

    pub(in crate::open_window) fn persist_recent_snapshot(&mut self, cx: &mut Context<Self>) {
        let recent = self.recent.recent.clone();
        let choices = Arc::clone(&self.services.workspace.choices);
        self.spawn_job(
            cx,
            move || recent.save(choices.as_ref()),
            |workspace, result, cx| {
                let failure = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(store_write_problem(Language::current(cx), &error)),
                    Err(failure) => Some(job_failure_problem(Language::current(cx), failure)),
                };
                if let Some(problem) = failure {
                    workspace.emit_problem(problem, cx);
                }
            },
        );
    }

    pub(super) fn file_operation_failed(
        &mut self,
        error: &kingfisher_app::browse_files::BrowseError,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        self.emit_problem(browse_problem(language, error), cx);
    }
}
