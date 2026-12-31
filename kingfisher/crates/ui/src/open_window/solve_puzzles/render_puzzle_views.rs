//! Creating the solving and import views connected to one puzzle activity.

use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity};

use super::super::Workspace;
use super::{PuzzleLink, lock};
use crate::import_puzzles::{ImportAccess, ImportPuzzlesEvent, ImportPuzzlesView};
use crate::solve_puzzles::{PuzzleAccess, SolvePuzzlesEvent, SolvePuzzlesView};

pub(super) fn create_solve_view(
    link: &PuzzleLink,
    cx: &mut Context<Workspace>,
) -> Entity<SolvePuzzlesView> {
    let access = solve_access(link);
    let event_link = link.clone();
    cx.new(|cx| {
        let mut view = SolvePuzzlesView::new(access, cx);
        view.set_event_handler(move |event: SolvePuzzlesEvent, cx| {
            event_link.on_solve_event(event, cx);
        });
        view
    })
}

pub(super) fn create_import_view(
    link: &PuzzleLink,
    cx: &mut Context<Workspace>,
) -> Entity<ImportPuzzlesView> {
    let access = import_access(link);
    let event_link = link.clone();
    cx.new(|cx| {
        let mut view = ImportPuzzlesView::new(access, cx);
        view.set_event_handler(move |event: ImportPuzzlesEvent, cx| {
            event_link.on_import_event(event, cx);
        });
        view
    })
}

fn solve_access(link: &PuzzleLink) -> PuzzleAccess {
    let read_slot = Arc::clone(&link.solve_slot);
    let clock = Arc::clone(&link.clock);
    let update_link = link.clone();
    PuzzleAccess::new(
        move |_| lock(&read_slot).clone(),
        move |_| clock(),
        move |cx, action, now| {
            let weak = update_link.workspace.clone();
            weak.update(cx, |workspace, cx| {
                workspace.apply_puzzle_action(&update_link, action, now, cx)
            })
            .ok()
            .flatten()
        },
    )
}

fn import_access(link: &PuzzleLink) -> ImportAccess {
    let read_slot = Arc::clone(&link.import_slot);
    let update_link = link.clone();
    ImportAccess::new(
        move |_| lock(&read_slot).clone(),
        move |cx, action, now| {
            let weak = update_link.workspace.clone();
            weak.update(cx, |workspace, cx| {
                workspace.apply_import_action(&update_link, action, now, cx)
            })
            .ok()
            .flatten()
        },
    )
}
