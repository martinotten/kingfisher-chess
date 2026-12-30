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
        let shelf = Arc::clone(&self.file_shelf);
        let root = self.file_root.clone();
        self.browse_view.update(cx, |view, cx| {
            view.set_root(root, cx);
            view.set_loading(true, cx);
        });
        self.spawn_job(
            cx,
            move || kingfisher_app::browse_files::list_entries(shelf.as_ref()),
            |workspace, result, cx| workspace.files_listed(result, cx),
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
                let absolute = self.file_root.join(path.as_path());
                self.show_page(Page::Board, cx);
                self.open_paths(vec![absolute], cx);
            }
        }
    }

    fn spawn_create_file(&mut self, request: NewFileRequest, cx: &mut Context<Self>) {
        let shelf = Arc::clone(&self.file_shelf);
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
        let shelf = Arc::clone(&self.file_shelf);
        self.spawn_job(
            cx,
            move || kingfisher_app::browse_files::create_folder(shelf.as_ref(), parent, &name),
            |workspace, result, cx| workspace.files_changed(result, cx),
        );
    }

    fn spawn_rename(&mut self, request: RenameRequest, cx: &mut Context<Self>) {
        let shelf = Arc::clone(&self.file_shelf);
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
            |workspace, result, cx| workspace.files_renamed(result, cx),
        );
    }

    fn spawn_remove(
        &mut self,
        path: kingfisher_app::browse_files::EntryPath,
        cx: &mut Context<Self>,
    ) {
        let shelf = Arc::clone(&self.file_shelf);
        self.spawn_job(
            cx,
            move || kingfisher_app::browse_files::remove_entry(shelf.as_ref(), &path),
            |workspace, result, cx| workspace.files_changed(result, cx),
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
                self.browse_view.update(cx, |view, cx| {
                    view.replace_path(&from, &to, cx);
                    view.close_dialog(cx);
                });
                self.refresh_files(cx);
            }
            Ok(Err(error)) => self.file_operation_failed(&error, cx),
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
            }
        }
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
        let language = Language::current(cx);
        let title = tr!(language, "files.choose_folder");
        let prompts = Arc::clone(&self.services.game.prompts);
        let data_dir = self.services.game.data_dir.clone();
        let future = prompts.prompt_for_folder(&*cx, title, &data_dir);
        cx.spawn(async move |weak, cx| {
            let result = future.await;
            drop(weak.update(cx, |workspace, cx| {
                workspace.files_folder_chosen(result, cx);
            }));
        })
        .detach();
    }

    fn files_folder_chosen(
        &mut self,
        result: Result<Option<PathBuf>, super::PromptError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Some(root)) => self.open_file_root(root, cx),
            Ok(None) => {}
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(prompt_problem(language, &error), cx);
            }
        }
    }

    fn open_file_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let opener = Arc::clone(&self.services.files.opener);
        let opened_root = root.clone();
        self.spawn_job(
            cx,
            move || opener.open(&opened_root),
            move |workspace, result, cx| match result {
                Ok(Ok(shelf)) => {
                    workspace.file_shelf = shelf;
                    workspace.file_root = root;
                    workspace
                        .browse_view
                        .update(cx, |view, cx| view.close_dialog(cx));
                    workspace.refresh_files(cx);
                }
                Ok(Err(error)) => workspace.file_operation_failed(&error, cx),
                Err(failure) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(job_failure_problem(language, failure), cx);
                }
            },
        );
    }
}
