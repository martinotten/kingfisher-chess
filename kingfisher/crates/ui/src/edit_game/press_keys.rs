//! Keyboard commands of the game editor.

use gpui::{App, Context, Focusable, KeyDownEvent, Window};
use kingfisher_domain::edit_tree::Edit;

use super::list_commands::COMMAND_TABLE;
use super::report_moves::command_event;
use super::{CommandId, EditGameView};
use crate::assign_keys::pressed_command;
use crate::translate_text::Language;

fn plain_key(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    !modifiers.control && !modifiers.platform && !modifiers.alt && !modifiers.function
}

/// Whether the focused control inside the side panel uses `key` itself.
fn control_uses_key(window: &Window, key: &str) -> bool {
    window.context_stack().iter().any(|context| {
        let name = context.primary().map(|entry| entry.key.as_ref());
        match name {
            Some("analysis_line") => matches!(key, "left" | "right"),
            Some("review_chart") => matches!(key, "left" | "right" | "home" | "end"),
            Some("explorer_moves" | "review_mistakes") => {
                matches!(key, "up" | "down" | "home" | "end" | "pageup" | "pagedown")
            }
            Some("text_input") => key != "f12",
            _ => false,
        }
    })
}

impl EditGameView {
    pub(crate) fn select_node(
        &mut self,
        node: kingfisher_domain::game_tree::NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        window.focus(&self.list_focus, cx);
        self.update_game(cx, |game| {
            let _ = game.go_to(node);
        });
    }

    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.comment.is_some() && self.comment_focused(window, cx) {
            self.handle_comment_key(event, window, cx);
            return;
        }
        // An open menu has the keys to itself.
        if self.context_menu.is_some() || self.handle_tag_key(event, window, cx) {
            return;
        }
        if control_uses_key(window, event.keystroke.key.as_str()) {
            return;
        }
        if self.board.read(cx).is_entering() && plain_key(event) {
            return;
        }
        let commands = COMMAND_TABLE.iter().map(|spec| (spec.id, spec.key));
        let Some(id) = pressed_command(commands, &event.keystroke, cx) else {
            return;
        };
        let language = Language::current(cx);
        if !self.command_entry(id, language).enabled {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.execute_command(id, window, cx);
    }

    fn handle_comment_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if key == "escape" {
            window.prevent_default();
            cx.stop_propagation();
            self.cancel_comment(window, cx);
            return;
        }
        if key == "enter" && modifiers.secondary(cx) {
            window.prevent_default();
            cx.stop_propagation();
            self.apply_comment(window, cx);
        }
    }

    fn comment_focused(&self, window: &Window, cx: &App) -> bool {
        self.comment.as_ref().is_some_and(|edit| {
            edit.input
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        })
    }

    pub(super) fn execute_command(
        &mut self,
        id: CommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.snapshot.as_ref().map(|item| item.selected);
        if let Some(event) = command_event(id) {
            return self.emit_event(event, cx);
        }
        match id {
            CommandId::Comment => self.start_comment(window, cx),
            CommandId::ShowMoves => self.show_panel(super::GamePanel::Moves, cx),
            CommandId::ShowExplorer => self.show_panel(super::GamePanel::Explorer, cx),
            CommandId::ShowReport => self.show_panel(super::GamePanel::Report, cx),
            CommandId::ShowInfo => self.show_panel(super::GamePanel::Info, cx),
            CommandId::ReviewGame => {
                self.show_panel(super::GamePanel::Report, cx);
                self.emit_event(super::EditGameEvent::ReviewGame, cx);
            }
            CommandId::OpenMenu => {
                self.show_panel(super::GamePanel::Moves, cx);
                if let Some(request) = self.selected_row_menu_request() {
                    self.open_context_menu(request, window, cx);
                }
            }
            CommandId::Promote => self.apply_to_selected(selected, cx, Edit::Promote),
            CommandId::MakeMain => self.apply_to_selected(selected, cx, Edit::MakeMain),
            CommandId::Delete => self.apply_to_selected(selected, cx, Edit::Delete),
            CommandId::Glyph1
            | CommandId::Glyph2
            | CommandId::Glyph3
            | CommandId::Glyph4
            | CommandId::Glyph5
            | CommandId::Glyph6 => self.execute_glyph(id, selected, cx),
            CommandId::ClearShapes => self.clear_shapes(cx),
            CommandId::CopyPgn => self.copy_pgn(cx),
            CommandId::CopyFen => self.copy_fen(cx),
            CommandId::SaveImage => self.save_image(cx),
            CommandId::Flip => self.update_game(cx, |game| game.flip()),
            CommandId::Undo => self.execute_undo(false, cx),
            CommandId::Redo => self.execute_undo(true, cx),
            other => self.execute_navigation(other, cx),
        }
    }

    fn apply_to_selected(
        &mut self,
        selected: Option<kingfisher_domain::game_tree::NodeId>,
        cx: &mut Context<Self>,
        edit: impl FnOnce(kingfisher_domain::game_tree::NodeId) -> Edit,
    ) {
        let Some(node) = selected else {
            return;
        };
        let edit = edit(node);
        self.update_result(cx, |game| game.apply(edit.clone()).map(|_| ()));
    }

    fn execute_glyph(
        &mut self,
        id: CommandId,
        selected: Option<kingfisher_domain::game_tree::NodeId>,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = selected else {
            return;
        };
        let Some(glyph) = super::build_commands::glyph_for_command(id) else {
            return;
        };
        self.update_result(cx, |game| {
            game.apply(Edit::ToggleGlyph { node, glyph }).map(|_| ())
        });
    }

    fn execute_undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        self.update_game(cx, |game| {
            if redo {
                let _ = game.redo();
            } else {
                let _ = game.undo();
            }
        });
    }

    fn execute_navigation(&mut self, id: CommandId, cx: &mut Context<Self>) {
        self.update_game(cx, |game| match id {
            CommandId::Previous => {
                let _ = game.previous_move();
            }
            CommandId::Next => {
                let _ = game.next_move();
            }
            CommandId::PreviousVariation => {
                let _ = game.previous_variation();
            }
            CommandId::NextVariation => {
                let _ = game.next_variation();
            }
            CommandId::Start => {
                let _ = game.go_to_start();
            }
            CommandId::End => {
                let _ = game.go_to_end();
            }
            CommandId::VariationStart => {
                let _ = game.go_to_variation_start();
            }
            CommandId::VariationEnd => {
                let _ = game.go_to_variation_end();
            }
            CommandId::PreviousBranchingPoint => {
                let _ = game.previous_branching_point();
            }
            CommandId::NextBranchingPoint => {
                let _ = game.next_branching_point();
            }
            _ => {}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    #[test]
    fn plain_keys_accept_only_unmodified_key_presses() {
        let event = |modifiers| KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: "right".to_owned(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        };
        assert!(plain_key(&event(gpui::Modifiers::default())));
        for modifiers in [
            gpui::Modifiers {
                control: true,
                ..gpui::Modifiers::default()
            },
            gpui::Modifiers {
                platform: true,
                ..gpui::Modifiers::default()
            },
            gpui::Modifiers {
                alt: true,
                ..gpui::Modifiers::default()
            },
            gpui::Modifiers {
                function: true,
                ..gpui::Modifiers::default()
            },
        ] {
            assert!(!plain_key(&event(modifiers)));
        }
    }
}
