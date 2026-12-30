//! Opening files from dialogs, drops, recent files and the command line.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::WeakEntity;

use gpui::{AppContext as _, Context, ExternalPaths};
use kingfisher_app::locate_game::OpenedFile;
use kingfisher_app::open_game::{
    OpenGameError, RECENT_LIMIT, RecentEntry, filter_dropped, open_file,
};
use kingfisher_app::remember_choice::StoreError;

use super::report_problems::{open_error_problem, prompt_problem, store_write_problem};
use super::start_environment::PromptError;
use super::{ChooserState, ChooserTarget, Workspace};
use crate::open_game::{ChooserEvent, ChooserRow, GameChooserView};
use crate::translate_text::{Language, tr};

struct OpenBatch {
    files: Vec<OpenedFile>,
    errors: Vec<OpenGameError>,
}

type PathResult = Result<Option<Vec<PathBuf>>, PromptError>;
type NewPathResult = Result<Option<PathBuf>, PromptError>;

fn defer_chooser_event(weak: WeakEntity<Workspace>, event: ChooserEvent, cx: &mut gpui::App) {
    super::start_workspace::defer_update(cx, weak, move |workspace, cx| {
        workspace.on_chooser_event(event, cx);
    });
}

impl Workspace {
    pub(super) fn prompt_open_files(&mut self, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let title = tr!(language, "open.dialog.title");
        let prompts = Arc::clone(&self.services.prompts);
        let data_dir = self.services.data_dir.clone();
        let future = prompts.prompt_for_paths(&*cx, title, &data_dir);
        cx.spawn(async move |weak, cx| {
            let result = future.await;
            drop(weak.update(cx, |workspace, cx| {
                workspace.open_dialog_result(result, cx);
            }));
        })
        .detach();
    }

    fn open_dialog_result(&mut self, result: PathResult, cx: &mut Context<Self>) {
        match result {
            Ok(Some(paths)) => self.open_paths(paths, cx),
            Ok(None) => {}
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(prompt_problem(language, &error), cx);
            }
        }
    }

    pub(super) fn prompt_new_path(
        &mut self,
        cx: &mut Context<Self>,
        suggested: Option<&str>,
        completion: impl FnOnce(&mut Self, NewPathResult, &mut Context<Self>) + 'static,
    ) {
        let language = Language::current(cx);
        let title = tr!(language, "save.dialog.title");
        let prompts = Arc::clone(&self.services.prompts);
        let data_dir = self.services.data_dir.clone();
        let prompt = super::start_environment::NewPathPrompt {
            title,
            directory: &data_dir,
            suggested_name: suggested,
        };
        let future = prompts.prompt_for_new_path(&*cx, prompt);
        cx.spawn(async move |weak, cx| {
            let result = future.await;
            drop(weak.update(cx, |workspace, cx| completion(workspace, result, cx)));
        })
        .detach();
    }

    pub(super) fn prompt_existing_paths(
        &mut self,
        cx: &mut Context<Self>,
        title: &'static str,
        completion: impl FnOnce(&mut Self, PathResult, &mut Context<Self>) + 'static,
    ) {
        let prompts = Arc::clone(&self.services.prompts);
        let data_dir = self.services.data_dir.clone();
        let future = prompts.prompt_for_paths(&*cx, title, &data_dir);
        cx.spawn(async move |weak, cx| {
            let result = future.await;
            drop(weak.update(cx, |workspace, cx| completion(workspace, result, cx)));
        })
        .detach();
    }

    pub(super) fn on_drop(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let filtered = filter_dropped(paths.0.iter().cloned());
        if !filtered.is_empty() {
            self.open_paths(filtered, cx);
        }
    }

    pub(super) fn open_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let reader = Arc::clone(&self.services.reader);
        self.spawn_job(
            cx,
            move || {
                let mut files = Vec::new();
                let mut errors = Vec::new();
                for path in paths {
                    match open_file(reader.as_ref(), &path) {
                        Ok(file) => files.push(file),
                        Err(error) => errors.push(error),
                    }
                }
                OpenBatch { files, errors }
            },
            |workspace, batch, cx| workspace.finish_open_batch(batch, cx),
        );
    }

    fn finish_open_batch(&mut self, batch: OpenBatch, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        for error in &batch.errors {
            self.emit_problem(open_error_problem(language, error), cx);
        }
        let total: usize = batch.files.iter().map(OpenedFile::len).sum();
        if total == 0 {
            return;
        }
        if total == 1 {
            let file = batch.files.into_iter().next();
            if let Some(file) = file {
                self.open_game_from_file(file, 0, cx);
            }
            return;
        }
        self.show_chooser(batch.files, cx);
    }

    fn show_chooser(&mut self, files: Vec<OpenedFile>, cx: &mut Context<Self>) {
        let mut rows = Vec::new();
        let mut targets = Vec::new();
        for (file_index, file) in files.iter().enumerate() {
            let detail = super::report_problems::path_text(file.path());
            for summary in file.games() {
                rows.push(ChooserRow {
                    label: summary.label(),
                    detail: detail.clone(),
                });
                targets.push(ChooserTarget {
                    file: file_index,
                    game: summary.index,
                });
            }
        }
        let weak = cx.weak_entity();
        let view = cx.new(|cx| {
            let mut view = GameChooserView::new(rows, cx);
            let weak = weak.clone();
            view.set_event_handler(move |event, cx| defer_chooser_event(weak.clone(), event, cx));
            view
        });
        self.chooser = Some(ChooserState {
            files,
            targets,
            view,
        });
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn on_chooser_event(&mut self, event: ChooserEvent, cx: &mut Context<Self>) {
        match event {
            ChooserEvent::Cancel => {
                self.chooser = None;
                self.focus_active(cx);
                cx.notify();
            }
            ChooserEvent::Choose(index) => {
                let Some(state) = self.chooser.take() else {
                    return;
                };
                let selected = state.targets.get(index).and_then(|target| {
                    state
                        .files
                        .get(target.file)
                        .cloned()
                        .map(|file| (file, target.game))
                });
                self.focus_active(cx);
                if let Some((file, game)) = selected {
                    self.open_game_from_file(file, game, cx);
                }
                cx.notify();
            }
        }
    }

    fn open_game_from_file(&mut self, file: OpenedFile, index: usize, cx: &mut Context<Self>) {
        self.spawn_job(
            cx,
            move || file.open_game(index).map_err(OpenGameError::from),
            |workspace, result, cx| match result {
                Ok(opened) => {
                    workspace.open_loaded_from_job(opened, cx);
                }
                Err(error) => {
                    let language = Language::current(cx);
                    workspace.emit_problem(open_error_problem(language, &error), cx);
                }
            },
        );
    }

    pub(super) fn open_loaded_from_job(
        &mut self,
        opened: kingfisher_app::locate_game::OpenedGame,
        cx: &mut Context<Self>,
    ) {
        let path = opened.place.path.clone();
        self.open_loaded_game(opened, cx);
        self.record_recent(path, cx);
    }

    pub(super) fn record_recent(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let mut entries = self.recent_entries.clone();
        entries.retain(|entry| entry.path != path);
        entries.insert(
            0,
            RecentEntry {
                path: path.clone(),
                available: true,
            },
        );
        entries.truncate(RECENT_LIMIT);
        self.recent_entries = entries;
        self.sync_start_page(cx);
        let mut next = self.recent.clone();
        let choices = Arc::clone(&self.services.choices);
        let stored_path = path;
        self.spawn_job(
            cx,
            move || {
                let result = next.record(stored_path, choices.as_ref());
                (next, result)
            },
            |workspace, (next, result), cx| {
                workspace.recent = next;
                if let Err(error) = result {
                    report_store_error(workspace, &error, cx);
                }
            },
        );
    }
}

pub(super) fn report_store_error(
    workspace: &mut Workspace,
    error: &StoreError,
    cx: &mut Context<Workspace>,
) {
    let language = Language::current(cx);
    workspace.emit_problem(store_write_problem(language, error), cx);
}
