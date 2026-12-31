//! Opening what this start of the program asks for, and what later starts hand over.

use futures_util::StreamExt as _;
use gpui::Context;
use kingfisher_app::open_game::Launch;

use super::Workspace;
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

impl Workspace {
    /// Takes one launch after the other until the window closes. From then on a
    /// later start is refused and waits until it can open a window of its own.
    pub(super) fn follow_launches(&mut self, cx: &mut Context<Self>) {
        let (_, closed) = futures_channel::mpsc::unbounded();
        let mut launches = std::mem::replace(&mut self.services.workspace.launches, closed);
        self.launches = cx.spawn(async move |weak, cx| {
            while let Some(launch) = launches.next().await {
                drop(weak.update(cx, |workspace, cx| workspace.open_launch(launch, cx)));
            }
        });
    }

    fn open_launch(&mut self, launch: Launch, cx: &mut Context<Self>) {
        self.raise_window(cx);
        let language = Language::current(cx);
        for error in launch.errors {
            let problem = Problem::new(
                format!("{} {error}", tr!(language, "open.error.launch")),
                tr!(language, "open.action.check_input"),
            );
            self.emit_problem(problem, cx);
        }
        self.open_paths(launch.paths, cx);
        // One dialog asks for one game; a browser sends one link at a time.
        if let Some(link) = launch.links.into_iter().next_back() {
            self.open_linked_game(&link, cx);
        }
    }

    /// Whoever opens a file elsewhere expects to see it.
    fn raise_window(&self, cx: &mut Context<Self>) {
        let Some(window) = self.window_handle else {
            return;
        };
        cx.defer(move |cx| {
            cx.activate(true);
            drop(window.update(cx, |_, window, _| window.activate_window()));
        });
    }
}
