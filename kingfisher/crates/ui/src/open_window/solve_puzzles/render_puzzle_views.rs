//! Creating the solving and import views connected to one puzzle activity.

use gpui::{AppContext as _, Context, Entity};

use super::super::Workspace;
use super::super::start_workspace::defer_update;
use super::PuzzleLink;
use crate::import_puzzles::{ImportAccess, ImportPuzzlesView};
use crate::solve_puzzles::{PuzzleAccess, SolvePuzzlesView};

pub(super) fn create_solve_view(
    link: &PuzzleLink,
    cx: &mut Context<Workspace>,
) -> Entity<SolvePuzzlesView> {
    let (read, clock, update, events) = (link.clone(), link.clone(), link.clone(), link.clone());
    let access = PuzzleAccess::new(
        move |_| Some(read.open_state()?.flow.snapshot()),
        move |_| clock.now(),
        move |cx, action, _| {
            let applied = update.workspace.update(cx, |workspace, cx| {
                workspace.apply_puzzle_action(&update, action, cx)
            });
            applied.ok().flatten()
        },
    );
    cx.new(|cx| {
        let mut view = SolvePuzzlesView::new(access, cx);
        view.set_event_handler(move |event, cx| {
            let link = events.clone();
            defer_update(cx, events.workspace.clone(), move |workspace, cx| {
                workspace.on_solve_event(&link, event, cx);
            });
        });
        view
    })
}

pub(super) fn create_import_view(
    link: &PuzzleLink,
    cx: &mut Context<Workspace>,
) -> Entity<ImportPuzzlesView> {
    let (read, update, events) = (link.clone(), link.clone(), link.clone());
    let access = ImportAccess::new(
        move |_| Some(read.open_state()?.import.snapshot()),
        move |cx, action, _| {
            let applied = update.workspace.update(cx, |workspace, cx| {
                workspace.apply_import_action(&update, action, cx)
            });
            applied.ok().flatten()
        },
    );
    cx.new(|cx| {
        let mut view = ImportPuzzlesView::new(access, cx);
        let sender = cx.weak_entity();
        view.set_event_handler(move |event, cx| {
            let Some(view) = sender.upgrade() else {
                return;
            };
            let link = events.clone();
            defer_update(cx, events.workspace.clone(), move |workspace, cx| {
                workspace.on_import_event(&link, (view, event), cx);
            });
        });
        view
    })
}
