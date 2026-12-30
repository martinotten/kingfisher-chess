//! Connecting the Files page view to the browse_files flow and its jobs.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;

use super::report_problems::{browse_problem, job_failure_problem, prompt_problem};
use super::{JobFailure, Page, Workspace};
use crate::browse_files::BrowseFilesEvent;
use crate::translate_text::{Language, tr};

struct NewFileRequest {
    parent: kingfisher_app::browse_files::EntryPath,
    name: String,
    kind: kingfisher_app::browse_files::FileKind,
}

struct RenameRequest {
    path: kingfisher_app::browse_files::EntryPath,
    name: String,
    folder: bool,
}

impl Workspace {
    pub(super) fn refresh_files(&mut self, cx: &mut Context<Self>) {
        let job = self.files.begin_list();
        let shelf = self.files.shelf();
        let root = self.files.root().to_path_buf();
        self.browse_view.update(cx, |view, cx| {
            view.set_root(root, cx);
            view.set_loading(true, cx);
        });
        self.spawn_job(
            cx,
            move || kingfisher_app::browse_files::list_entries(shelf.as_ref()),
            move |workspace, result, cx| {
                if let Some(result) = workspace.files.finish_list(job, result) {
                    workspace.files_listed(result, cx);
                }
            },
        );
    }

    fn files_listed(
        &mut self,
        result: Result<
            Result<
                Vec<kingfisher_app::browse_files::FileEntry>,
                kingfisher_app::browse_files::BrowseError,
            >,
            JobFailure,
        >,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        match result {
            Ok(Ok(entries)) => {
                self.browse_view
                    .update(cx, |view, cx| view.set_entries(entries, cx));
            }
            Ok(Err(error)) => {
                let problem = browse_problem(language, &error);
                self.files_failed(problem, cx);
            }
            Err(failure) => {
                let problem = job_failure_problem(language, failure);
                self.files_failed(problem, cx);
            }
        }
    }

    fn files_failed(&mut self, problem: crate::report_problem::Problem, cx: &mut Context<Self>) {
        self.emit_problem(problem.clone(), cx);
        self.browse_view
            .update(cx, |view, cx| view.set_failure(problem, cx));
    }

    pub(super) fn on_browse_files_event(
        &mut self,
        event: BrowseFilesEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            BrowseFilesEvent::Refresh => self.refresh_files(cx),
            BrowseFilesEvent::ChooseFolder => self.choose_files_folder(cx),
            BrowseFilesEvent::CreateFile { parent, name, kind } => {
                let request = NewFileRequest { parent, name, kind };
                self.spawn_create_file(request, cx);
            }
            BrowseFilesEvent::CreateFolder { parent, name } => {
                self.spawn_create_folder(parent, name, cx);
            }
            BrowseFilesEvent::Rename { path, name, folder } => {
                let request = RenameRequest { path, name, folder };
                self.spawn_rename(request, cx);
            }
            BrowseFilesEvent::Remove { path } => self.spawn_remove(path, cx),
            BrowseFilesEvent::OpenFile { path } => {
                let absolute = self.files.root().join(path.as_path());
                self.show_page(Page::Board, cx);
                self.open_paths(vec![absolute], cx);
            }
        }
    }

    fn spawn_create_file(&mut self, request: NewFileRequest, cx: &mut Context<Self>) {
        let shelf = self.files.shelf();
        self.spawn_job(
            cx,
            move || {
                kingfisher_app::browse_files::create_file(
                    shelf.as_ref(),
                    request.parent,
                    &request.name,
                    request.kind,
                )
            },
            |workspace, result, cx| workspace.files_changed(result, cx),
        );
    }

    fn spawn_create_folder(
        &mut self,
        parent: kingfisher_app::browse_files::EntryPath,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let shelf = self.files.shelf();
        self.spawn_job(
            cx,
            move || kingfisher_app::browse_files::create_folder(shelf.as_ref(), parent, &name),
            |workspace, result, cx| workspace.files_changed(result, cx),
        );
    }

    fn spawn_rename(&mut self, request: RenameRequest, cx: &mut Context<Self>) {
        let shelf = self.files.shelf();
        let root = self.files.root().to_path_buf();
        let from = request.path.clone();
        self.spawn_job(
            cx,
            move || {
                kingfisher_app::browse_files::rename_entry(
                    shelf.as_ref(),
                    request.path,
                    &request.name,
                    request.folder,
                )
                .map(|to| (from, to))
            },
            move |workspace, result, cx| workspace.files_renamed(&root, result, cx),
        );
    }

    fn spawn_remove(
        &mut self,
        path: kingfisher_app::browse_files::EntryPath,
        cx: &mut Context<Self>,
    ) {
        let shelf = self.files.shelf();
        let root = self.files.root().to_path_buf();
        let removed = root.join(path.as_path());
        self.spawn_job(
            cx,
            move || kingfisher_app::browse_files::remove_entry(shelf.as_ref(), &path),
            move |workspace, result, cx| workspace.files_removed(&removed, result, cx),
        );
    }

    fn files_changed<T>(
        &mut self,
        result: Result<Result<T, kingfisher_app::browse_files::BrowseError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Ok(_)) => {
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

    fn persist_recent_snapshot(&mut self, cx: &mut Context<Self>) {
        let recent = self.recent.recent.clone();
        let choices = Arc::clone(&self.services.workspace.choices);
        self.spawn_job(
            cx,
            move || recent.save(choices.as_ref()),
            |workspace, result, cx| {
                let failure = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(super::report_problems::store_write_problem(
                        Language::current(cx),
                        &error,
                    )),
                    Err(failure) => Some(job_failure_problem(Language::current(cx), failure)),
                };
                if let Some(problem) = failure {
                    workspace.emit_problem(problem, cx);
                }
            },
        );
    }

    fn file_operation_failed(
        &mut self,
        error: &kingfisher_app::browse_files::BrowseError,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        self.emit_problem(browse_problem(language, error), cx);
    }

    fn choose_files_folder(&mut self, cx: &mut Context<Self>) {
        let job = self.files.begin_folder();
        let language = Language::current(cx);
        let title = tr!(language, "files.choose_folder");
        let prompts = Arc::clone(&self.services.game.prompts);
        let data_dir = self.services.game.data_dir.clone();
        let future = prompts.prompt_for_folder(&*cx, title, &data_dir);
        cx.spawn(async move |weak, cx| {
            let result = future.await;
            drop(weak.update(cx, |workspace, cx| {
                workspace.files_folder_chosen(job, result, cx);
            }));
        })
        .detach();
    }

    fn files_folder_chosen(
        &mut self,
        job: u64,
        result: Result<Option<PathBuf>, super::PromptError>,
        cx: &mut Context<Self>,
    ) {
        if !self.files.is_current_folder(job) {
            return;
        }
        match result {
            Ok(Some(root)) => self.open_file_root(job, root, cx),
            Ok(None) => {
                if self.files.cancel_folder(job) {
                    self.refresh_files(cx);
                }
            }
            Err(error) => {
                if self.files.cancel_folder(job) {
                    let language = Language::current(cx);
                    self.emit_problem(prompt_problem(language, &error), cx);
                }
            }
        }
    }

    fn open_file_root(&mut self, job: u64, root: PathBuf, cx: &mut Context<Self>) {
        let opener = Arc::clone(&self.services.files.opener);
        let opened_root = root.clone();
        self.spawn_job(
            cx,
            move || opener.open(&opened_root).map(|shelf| (opened_root, shelf)),
            move |workspace, result, cx| {
                let Some(result) = workspace.files.finish_folder(job, result) else {
                    return;
                };
                match result {
                    Ok(Ok(_root)) => {
                        workspace
                            .browse_view
                            .update(cx, |view, cx| view.close_dialog(cx));
                        workspace.refresh_files(cx);
                        if let Some(write) = workspace.files.request_root_save() {
                            workspace.start_root_write(write, cx);
                        }
                    }
                    Ok(Err(error)) => workspace.file_operation_failed(&error, cx),
                    Err(failure) => {
                        let language = Language::current(cx);
                        workspace.emit_problem(job_failure_problem(language, failure), cx);
                    }
                }
            },
        );
    }

    fn start_root_write(
        &mut self,
        write: kingfisher_app::remember_choice::Write<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let attempted = write.value().clone();
        let value = attempted.clone();
        let choices = Arc::clone(&self.services.workspace.choices);
        self.spawn_job(
            cx,
            move || kingfisher_app::browse_files::save_root(choices.as_ref(), &value),
            move |workspace, result, cx| {
                workspace.finish_root_write(result, attempted, cx);
            },
        );
    }

    fn finish_root_write(
        &mut self,
        result: Result<Result<(), kingfisher_app::remember_choice::StoreError>, JobFailure>,
        attempted: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let succeeded = match result {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                let language = Language::current(cx);
                self.emit_problem(
                    super::report_problems::store_write_problem(language, &error),
                    cx,
                );
                false
            }
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
                false
            }
        };
        let next = match self.files.save_finished(succeeded) {
            kingfisher_app::remember_choice::Next::Write(write) => Some(write),
            kingfisher_app::remember_choice::Next::Failed(kept) if kept != attempted => {
                self.files.retry_save()
            }
            kingfisher_app::remember_choice::Next::Done
            | kingfisher_app::remember_choice::Next::Failed(_) => None,
        };
        if let Some(write) = next {
            self.start_root_write(write, cx);
        }
        self.drain_pending_closes(cx);
    }
}
