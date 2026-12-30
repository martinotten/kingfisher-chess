//! Keyboard commands and focus rules of the puzzle solving view.

use gpui::{App, Context, Focusable, KeyDownEvent, Window};
use kingfisher_app::solve_puzzles::PuzzleAction;

use super::{CommandId, SolvePuzzlesEvent, SolvePuzzlesView};

fn plain_key(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    !modifiers.control && !modifiers.platform && !modifiers.alt && !modifiers.function
}

fn secondary_or_modified(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    modifiers.control || modifiers.platform || modifiers.alt || modifiers.function
}

fn letter_command(key: &str) -> Option<CommandId> {
    match key {
        "n" | "N" => Some(CommandId::Next),
        "h" | "H" => Some(CommandId::Hint),
        "s" | "S" => Some(CommandId::ShowSolution),
        "r" | "R" => Some(CommandId::Replay),
        "a" | "A" => Some(CommandId::Analyse),
        "f" | "F" => Some(CommandId::ToggleFilter),
        _ => None,
    }
}

fn command_for_event(event: &KeyDownEvent) -> Option<CommandId> {
    if secondary_or_modified(event) {
        return None;
    }
    let key = event.keystroke.key.as_str();
    if event.keystroke.modifiers.shift {
        return None;
    }
    match key {
        "left" => Some(CommandId::ReplayBack),
        "right" => Some(CommandId::ReplayForward),
        "home" => Some(CommandId::ReplayStart),
        "end" => Some(CommandId::ReplayEnd),
        _ if key.chars().count() == 1 => letter_command(key),
        _ => None,
    }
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
        let Some(id) = command_for_event(event) else {
            return;
        };
        if !super::build_commands::command_enabled(id, self.snapshot.as_deref()) {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.execute_command(id, window, cx);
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
                self.filter_open = !self.filter_open;
                cx.notify();
            }
            CommandId::ChangeFilter => {
                self.filter_open = true;
                let handle = self.min_input.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
                cx.notify();
            }
            CommandId::Analyse => self.emit_analyse(cx),
            CommandId::ImportList => self.emit_event(SolvePuzzlesEvent::ImportList, cx),
            CommandId::OpenDatabase => self.emit_event(SolvePuzzlesEvent::ChooseDatabase, cx),
        }
    }

    fn emit_analyse(&self, cx: &mut App) {
        let Some(pgn) = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.analysis_pgn.clone())
        else {
            return;
        };
        self.emit_event(SolvePuzzlesEvent::OpenGame { pgn }, cx);
    }
}
