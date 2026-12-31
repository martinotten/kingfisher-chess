//! Applying puzzle and import actions and showing their result.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::import_puzzles::{ImportAction, ImportSnapshot};
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleEffect};

use super::super::Workspace;
use super::super::start_workspace::defer_update;
use super::PuzzleLink;
use crate::solve_puzzles::PuzzleUpdate;

impl PuzzleLink {
    /// Counts solving time only while the tab can be seen.
    pub(super) fn set_visible(&self, visible: bool) {
        let now = self.now();
        let Some(mut state) = self.open_state() else {
            return;
        };
        if state.visible == visible {
            return;
        }
        state.visible = visible;
        let action = if visible {
            PuzzleAction::Resume
        } else {
            PuzzleAction::Pause
        };
        drop(state.flow.apply(action, now));
    }
}

impl Workspace {
    pub(super) fn apply_puzzle_action(
        &mut self,
        link: &PuzzleLink,
        action: PuzzleAction,
        cx: &mut Context<Self>,
    ) -> Option<PuzzleUpdate> {
        let (effects, snapshot) = {
            let mut state = link.open_state()?;
            if let PuzzleAction::OpenDatabase(path) = &action {
                state.requested = Some(path.clone());
            }
            let now = link.now();
            let effects = state.flow.apply(action, now);
            if !state.visible {
                // A puzzle that arrives behind another tab must not cost time.
                drop(state.flow.apply(PuzzleAction::Pause, now));
            }
            (effects, state.flow.snapshot())
        };
        let mut open_game = None;
        for effect in effects {
            match effect {
                PuzzleEffect::OpenGame { pgn } => open_game = Some(pgn),
                job => self.run_puzzle_effect(link, job, cx),
            }
        }
        self.reload_puzzles_later(link, cx);
        self.arm_timer(cx);
        Some(PuzzleUpdate {
            snapshot,
            open_game,
        })
    }

    pub(super) fn apply_import_action(
        &mut self,
        link: &PuzzleLink,
        action: ImportAction,
        cx: &mut Context<Self>,
    ) -> Option<Arc<ImportSnapshot>> {
        let (effects, snapshot) = {
            let mut state = link.open_state()?;
            (
                state.import.apply(action, link.now()),
                state.import.snapshot(),
            )
        };
        for effect in effects {
            self.run_import_effect(link, effect, cx);
        }
        self.reload_puzzles_later(link, cx);
        Some(snapshot)
    }

    /// Reloads the tab once the view that sent the action is free again.
    fn reload_puzzles_later(&self, link: &PuzzleLink, cx: &mut Context<Self>) {
        if !link.lock().visible {
            return;
        }
        let tab_id = link.tab_id;
        defer_update(cx, link.workspace.clone(), move |workspace, cx| {
            if let Some(activity) = workspace.activities.get_mut(&tab_id) {
                activity.reload(cx);
            }
        });
    }
}
