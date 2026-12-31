//! Keyboard commands and focus rules of the puzzle solving view.

use gpui::{App, Context, Focusable, KeyDownEvent, Window};
use kingfisher_app::solve_puzzles::PuzzleAction;

use super::build_commands::build_commands;
use super::{CommandId, SolvePuzzlesEvent, SolvePuzzlesView};
use crate::assign_keys::pressed_command;
use crate::translate_text::Language;

fn plain_key(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    !modifiers.control && !modifiers.platform && !modifiers.alt && !modifiers.function
}

fn text_focused(window: &Window, cx: &App, view: &SolvePuzzlesView) -> bool {
    view.min_input.read(cx).focus_handle(cx).is_focused(window)
        || view.max_input.read(cx).focus_handle(cx).is_focused(window)
        || view
            .theme_search
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
}

impl SolvePuzzlesView {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text_focused(window, cx, self) {
            return;
        }
        if plain_key(event) && self.board.read(cx).is_entering() {
            return;
        }
        let commands = build_commands(self.snapshot.as_deref(), Language::current(cx));
        let commands = commands
            .iter()
            .map(|entry| ((entry.id, entry.enabled), entry.key));
        let Some((id, enabled)) = pressed_command(commands, &event.keystroke, cx) else {
            return;
        };
        if !enabled {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.execute_command(id, window, cx);
    }

    pub(super) fn show_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_open = true;
        let handle = self.min_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(super) fn execute_command(
        &mut self,
        id: CommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            CommandId::Next => self.dispatch(PuzzleAction::Next, cx),
            CommandId::Hint => self.dispatch(PuzzleAction::Hint, cx),
            CommandId::ShowSolution => self.dispatch(PuzzleAction::RevealSolution, cx),
            CommandId::Replay => self.dispatch(PuzzleAction::Replay, cx),
            CommandId::StartOver => self.dispatch(PuzzleAction::StartOver, cx),
            CommandId::ReplayBack => self.dispatch(PuzzleAction::ReplayBack, cx),
            CommandId::ReplayForward => self.dispatch(PuzzleAction::ReplayForward, cx),
            CommandId::ReplayStart => self.dispatch(PuzzleAction::ReplayStart, cx),
            CommandId::ReplayEnd => self.dispatch(PuzzleAction::ReplayEnd, cx),
            CommandId::DismissError => self.dispatch(PuzzleAction::DismissError, cx),
            CommandId::RetrySave => self.dispatch(PuzzleAction::RetrySave, cx),
            CommandId::ToggleFilter => {
                if self.filter_open {
                    self.filter_open = false;
                    cx.notify();
                } else {
                    self.show_filter(window, cx);
                }
            }
            CommandId::Analyse => self.dispatch(PuzzleAction::Analyse, cx),
            CommandId::ImportList => self.emit_event(SolvePuzzlesEvent::ImportList, cx),
            CommandId::OpenDatabase => self.emit_event(SolvePuzzlesEvent::ChooseDatabase, cx),
        }
    }
}
