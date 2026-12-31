//! Keyboard commands of the review view.

use gpui::{App, Context, KeyDownEvent, Window, px};
use kingfisher_domain::game_tree::NodeId;

use super::build_commands::CommandId;
use super::render_mistakes::ROW_HEIGHT as MISTAKE_HEIGHT;
use super::{ReviewGameEvent, ReviewGameView};
use crate::navigate_rows::{reveal_row, target_row};

impl ReviewGameView {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
            return;
        }
        for id in [CommandId::Cancel, CommandId::BackToReport] {
            if self.command_enabled(id, cx) {
                cx.stop_propagation();
                self.execute_command(id, cx);
                return;
            }
        }
    }

    /// Moves through the mistakes while their list has the focus.
    pub(super) fn on_mistakes_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let Some(row) = target_row(key, self.selected_mistake(), self.mistakes.len()) else {
            return;
        };
        cx.stop_propagation();
        reveal_row(&self.mistake_list, row, px(MISTAKE_HEIGHT));
        if let Some(node) = self.mistake_node(row) {
            self.emit_event(ReviewGameEvent::ShowNode(node), cx);
        }
        cx.notify();
    }

    fn selected_mistake(&self) -> Option<usize> {
        let selected = self.state.as_ref()?.selected_node;
        (0..self.mistakes.len()).find(|row| self.mistake_node(*row) == Some(selected))
    }

    fn mistake_node(&self, row: usize) -> Option<NodeId> {
        let report = self.state.as_ref()?.snapshot.report.as_ref()?;
        Some(report.moves.get(*self.mistakes.get(row)?)?.node)
    }

    pub(super) fn emit_event(&self, event: ReviewGameEvent, cx: &mut App) {
        (self.event_handler)(event, cx);
    }
}
