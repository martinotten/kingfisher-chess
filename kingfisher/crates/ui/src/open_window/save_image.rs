//! Asking for a file and saving the shown board into it.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::save_image::SaveImageRequest;

use super::Workspace;
use super::open_files::NewPathResult;
use super::report_problems::{job_failure_problem, prompt_problem};
use crate::save_image::error_problem;
use crate::translate_text::Language;

impl Workspace {
    /// Asks where the picture in `svg` belongs and saves it there.
    pub(super) fn save_board_image(&mut self, svg: String, cx: &mut Context<Self>) {
        self.prompt_new_path(cx, Some("board.png"), move |workspace, chosen, cx| {
            workspace.write_board_image(svg, chosen, cx);
        });
    }

    fn write_board_image(&mut self, svg: String, chosen: NewPathResult, cx: &mut Context<Self>) {
        let path = match chosen {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                return self.emit_problem(prompt_problem(Language::current(cx), &error), cx);
            }
        };
        let port = Arc::clone(&self.services.game.images);
        let request = SaveImageRequest { path, svg };
        self.spawn_job(
            cx,
            move || request.run(&port),
            |workspace, result, cx| {
                let language = Language::current(cx);
                let problem = match result {
                    Ok(Ok(())) => return,
                    Ok(Err(error)) => error_problem(language, &error),
                    Err(failure) => job_failure_problem(language, failure),
                };
                workspace.emit_problem(problem, cx);
            },
        );
    }
}
