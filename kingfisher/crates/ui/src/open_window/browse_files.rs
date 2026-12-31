//! Connecting the Files page view to the browse_files flow and its jobs.

mod browse_changes;
mod count_entries;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;

use kingfisher_app::browse_files::{
    BrowseError, EntryPath, FileChange, FileEntry, FileKind, create_file, create_folder,
    list_entries, save_root,
};
use kingfisher_app::remember_choice::{Next, StoreError, Write};

use super::report_problems::{browse_problem, job_failure_problem, prompt_problem};
use super::{JobFailure, Page, Workspace};
use crate::browse_files::BrowseFilesEvent;
use crate::translate_text::{Language, tr};

struct NewFileRequest {
    parent: EntryPath,
    name: String,
    kind: FileKind,
}

type BrowseResult<T> = Result<Result<T, BrowseError>, JobFailure>;

impl Workspace {
    pub(super) fn refresh_files(&mut self, cx: &mut Context<Self>) {
        self.stop_counting_files();
        let job = self.files.begin_list();
        let shelf = self.files.shelf();
        let root = self.files.root().to_path_buf();
        self.browse_view.update(cx, |view, cx| {
            view.set_root(root, cx);
            view.set_loading(true, cx);
        });
        self.spawn_job(
            cx,
            move || list_entries(shelf.as_ref()),
            move |workspace, result, cx| {
                if let Some(result) = workspace.files.finish_list(job, result) {
                    workspace.files_listed(result, cx);
                }
            },
        );
    }

    fn files_listed(&mut self, result: BrowseResult<Vec<FileEntry>>, cx: &mut Context<Self>) {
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
                let change = FileChange::Rename {
                    root: self.files.root().to_path_buf(),
                    path,
                    name,
                    folder,
                };
                self.queue_file_change(change, cx);
            }
            BrowseFilesEvent::Remove { path } => {
                let change = FileChange::Remove {
                    root: self.files.root().to_path_buf(),
                    path,
                };
                self.queue_file_change(change, cx);
            }
            BrowseFilesEvent::PracticeFile { path } => {
                let absolute = self.files.root().join(path.as_path());
                self.practice_file(absolute, cx);
            }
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
            move || create_file(shelf.as_ref(), request.parent, &request.name, request.kind),
            |workspace, result, cx| workspace.files_changed(result, cx),
        );
    }

    fn spawn_create_folder(&mut self, parent: EntryPath, name: String, cx: &mut Context<Self>) {
        let shelf = self.files.shelf();
        self.spawn_job(
            cx,
            move || create_folder(shelf.as_ref(), parent, &name),
            |workspace, result, cx| workspace.files_changed(result, cx),
        );
    }

    fn files_changed<T>(&mut self, result: BrowseResult<T>, cx: &mut Context<Self>) {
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

    pub(in crate::open_window) fn choose_files_folder(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::open_window) fn open_file_root(
        &mut self,
        job: u64,
        root: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let opener = Arc::clone(&self.services.files.opener);
        self.spawn_job(
            cx,
            move || opener.open(&root).map(|shelf| (root, shelf)),
            move |workspace, result, cx| {
                let Some(result) = workspace.files.finish_folder(job, result) else {
                    return;
                };
                match result {
                    Ok(Ok(_root)) => workspace.files_folder_opened(cx),
                    Ok(Err(error)) => workspace.file_operation_failed(&error, cx),
                    Err(failure) => {
                        let language = Language::current(cx);
                        workspace.emit_problem(job_failure_problem(language, failure), cx);
                    }
                }
            },
        );
    }

    pub(in crate::open_window) fn files_folder_opened(&mut self, cx: &mut Context<Self>) {
        self.browse_view
            .update(cx, |view, cx| view.close_dialog(cx));
        self.refresh_files(cx);
        self.sync_settings_page(cx);
        if let Some(write) = self.files.request_root_save() {
            self.start_root_write(write, cx);
        }
    }

    pub(super) fn reset_files_folder(&mut self, cx: &mut Context<Self>) {
        let job = self.files.begin_folder();
        let root = self.files.default_root().to_path_buf();
        self.open_file_root(job, root, cx);
    }

    pub(super) fn start_root_write(&mut self, write: Write<PathBuf>, cx: &mut Context<Self>) {
        let value = write.into_value();
        let choices = Arc::clone(&self.services.workspace.choices);
        self.spawn_job(
            cx,
            move || save_root(choices.as_ref(), &value),
            move |workspace, result, cx| {
                workspace.finish_root_write(result, cx);
            },
        );
    }

    pub(in crate::open_window) fn finish_root_write(
        &mut self,
        result: Result<Result<(), StoreError>, JobFailure>,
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
        if let Next::Write(write) = self.files.save_finished(succeeded) {
            self.start_root_write(write, cx);
        }
        self.drain_pending_closes(cx);
    }
}
