//! Rename and remove jobs that keep tabs, recent files and saves connected.

use std::path::Path;

use gpui::Context;
use kingfisher_app::browse_files::{
    BrowseError, EntryPath, FileChange, remove_entry, rename_entry,
};

use super::super::report_problems::{browse_problem, job_failure_problem};
use super::super::{JobFailure, Workspace};
use crate::translate_text::Language;

impl Workspace {
    pub(in crate::open_window) fn queue_file_change(
        &mut self,
        change: FileChange,
        cx: &mut Context<Self>,
    ) {
        self.files.queue_change(change);
        self.continue_file_changes(cx);
    }

    pub(in crate::open_window) fn continue_file_changes(&mut self, cx: &mut Context<Self>) {
        if self.files.change_running() || self.dialogs.has_questions() {
            return;
        }
        if let Some(change) = self.files.start_change() {
            self.spawn_file_change(change, cx);
        }
    }

    fn finish_file_change(&mut self, cx: &mut Context<Self>) {
        self.resume_waiting_saves(cx);
        self.tick_auto_save(cx);
        self.continue_file_changes(cx);
        self.arm_timer(cx);
        self.drain_pending_closes(cx);
    }

    fn spawn_file_change(&mut self, change: FileChange, cx: &mut Context<Self>) {
        let shelf = self.files.shelf();
        match change {
            FileChange::Rename {
                root,
                path,
                name,
                folder,
            } => {
                let from = path.clone();
                self.spawn_job(
                    cx,
                    move || rename_entry(shelf.as_ref(), path, &name, folder).map(|to| (from, to)),
                    move |workspace, result, cx| {
                        workspace.files.finish_change();
                        workspace.files_renamed(&root, result, cx);
                        workspace.finish_file_change(cx);
                    },
                );
            }
            FileChange::Remove { root, path } => {
                let removed = root.join(path.as_path());
                self.spawn_job(
                    cx,
                    move || remove_entry(shelf.as_ref(), &path),
                    move |workspace, result, cx| {
                        workspace.files.finish_change();
                        workspace.files_removed(&removed, result, cx);
                        workspace.finish_file_change(cx);
                    },
                );
            }
        }
    }

    fn files_renamed(
        &mut self,
        root: &Path,
        result: Result<Result<(EntryPath, EntryPath), BrowseError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Ok((from, to))) => {
                let from_abs = root.join(from.as_path());
                let to_abs = root.join(to.as_path());
                self.tabs.rename_path(&from_abs, &to_abs);
                self.recent.rename_path(&from_abs, &to_abs);
                self.rename_practised(&from_abs, &to_abs, cx);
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
        removed: &Path,
        result: Result<Result<(), BrowseError>, JobFailure>,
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
        self.save_recent_in_order(recent, cx);
    }

    pub(super) fn file_operation_failed(&mut self, error: &BrowseError, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.emit_problem(browse_problem(language, error), cx);
    }
}
