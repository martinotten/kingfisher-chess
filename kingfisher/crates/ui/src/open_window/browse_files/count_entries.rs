//! Counting the games of the files on the Files page, one file after the other.

use gpui::Context;
use kingfisher_app::browse_files::{BrowseError, EntryPath, count_games};
use kingfisher_app::run_jobs::Cancel;

use super::super::{JobFailure, Workspace};

impl Workspace {
    /// Counts the next visible file unless a count runs. The page asks again whenever it changes.
    pub(in crate::open_window) fn count_next_file(&mut self, cx: &mut Context<Self>) {
        if self.file_count.is_some() {
            return;
        }
        let Some(path) = self.browse_view.read(cx).next_uncounted().cloned() else {
            return;
        };
        let cancel = Cancel::new();
        self.file_count = Some(cancel.clone());
        let shelf = self.files.shelf();
        let (counted, job) = (path.clone(), cancel.clone());
        self.spawn_job(
            cx,
            move || count_games(shelf.as_ref(), &counted, &job),
            move |workspace, result, cx| {
                if !cancel.is_cancelled() {
                    workspace.file_counted(&path, result, cx);
                }
            },
        );
    }

    /// Ends a running count; another listing or folder comes.
    pub(super) fn stop_counting_files(&mut self) {
        if let Some(cancel) = self.file_count.take() {
            cancel.cancel();
        }
    }

    fn file_counted(
        &mut self,
        path: &EntryPath,
        result: Result<Result<u64, BrowseError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        self.file_count = None;
        let count = result.ok().and_then(Result::ok);
        self.browse_view
            .update(cx, |view, cx| view.set_game_count(path, count, cx));
    }
}
