//! Keyboard commands of the game editor.

use gpui::{App, Context, Focusable, KeyDownEvent, Window};
use kingfisher_domain::edit_tree::Edit;

use super::report_moves::command_event;
use super::{CommandId, EditGameView};
use crate::translate_text::Language;

fn secondary_command(key: &str, shift: bool) -> Option<CommandId> {
    match (key.to_ascii_lowercase().as_str(), shift) {
        ("z", false) => Some(CommandId::Undo),
        ("z", true) => Some(CommandId::Redo),
        ("l", false) => Some(CommandId::ClearShapes),
        ("k", false) => Some(CommandId::CopyPgn),
        ("k", true) => Some(CommandId::CopyFen),
        ("a", false) => Some(CommandId::ToggleEngines),
        ("b", false) => Some(CommandId::ToggleMoves),
        _ => None,
    }
}

fn plain_command(key: &str, shift: bool) -> Option<CommandId> {
    match (key, shift) {
        ("left", false) => Some(CommandId::Previous),
        ("right", false) => Some(CommandId::Next),
        ("up", false) => Some(CommandId::VariationStart),
        ("down", false) => Some(CommandId::VariationEnd),
        ("left", true) => Some(CommandId::PreviousBranchingPoint),
        ("right", true) => Some(CommandId::NextBranchingPoint),
        ("up", true) | ("home", _) => Some(CommandId::Start),
        ("down", true) | ("end", _) => Some(CommandId::End),
        ("delete", false) => Some(CommandId::Delete),
        ("1", false) => Some(CommandId::Glyph1),
        ("2", false) => Some(CommandId::Glyph2),
        ("3", false) => Some(CommandId::Glyph3),
        ("4", false) => Some(CommandId::Glyph4),
        ("5", false) => Some(CommandId::Glyph5),
        ("6", false) => Some(CommandId::Glyph6),
        ("f12", false) => Some(CommandId::ReviewGame),
        ("pageup", false) => Some(CommandId::PreviousGame),
        ("pagedown", false) => Some(CommandId::NextGame),
        _ => None,
    }
}

fn letter_command(key: &str, shift: bool) -> Option<CommandId> {
    if shift {
        return None;
    }
    match key.to_ascii_lowercase().as_str() {
        "f" => Some(CommandId::Flip),
        "c" => Some(CommandId::NextVariation),
        "x" => Some(CommandId::PreviousVariation),
        "d" => Some(CommandId::Comment),
        "a" => Some(CommandId::ShowMoves),
        "b" => Some(CommandId::ShowExplorer),
        "r" => Some(CommandId::ShowReport),
        "i" => Some(CommandId::ShowInfo),
        "z" => Some(CommandId::ToggleEvaluation),
        _ => None,
    }
}

/// Maps a key event to an editor command.
pub(crate) fn command_for_event(event: &KeyDownEvent, cx: &App) -> Option<CommandId> {
    command_for_event_on(event, cx.platform_info().is_mac())
}

fn command_for_event_on(event: &KeyDownEvent, is_mac: bool) -> Option<CommandId> {
    let key = event.keystroke.key.as_str();
    let modifiers = event.keystroke.modifiers;
    if modifiers.function || modifiers.alt {
        return None;
    }
    let secondary = if is_mac {
        modifiers.platform
    } else {
        modifiers.control
    };
    if secondary {
        return secondary_command(key, modifiers.shift);
    }
    // Ctrl on a Mac belongs to no command here.
    if modifiers.control || modifiers.platform {
        return None;
    }
    if key == "f10" {
        return modifiers.shift.then_some(CommandId::OpenMenu);
    }
    if key.eq_ignore_ascii_case("contextmenu") {
        return Some(CommandId::OpenMenu);
    }
    plain_command(key, modifiers.shift).or_else(|| letter_command(key, modifiers.shift))
}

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
        let Some(id) = command_for_event(event, cx) else {
            return;
        };
        let language = Language::current(cx);
        if !self.command_entry(id, language, cx).enabled {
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

    fn event(key: &str, modifiers: gpui::Modifiers) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: key.to_owned(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn modified_function_and_context_keys_map_safely() {
        assert_eq!(secondary_command("x", false), None);
        assert_eq!(secondary_command("z", false), Some(CommandId::Undo));
        assert_eq!(secondary_command("z", true), Some(CommandId::Redo));
        let alt = gpui::Modifiers {
            alt: true,
            ..gpui::Modifiers::default()
        };
        assert_eq!(command_for_event_on(&event("f", alt), false), None);
        let function = gpui::Modifiers {
            function: true,
            ..gpui::Modifiers::default()
        };
        assert_eq!(command_for_event_on(&event("f", function), false), None);
        assert_eq!(
            command_for_event_on(&event("contextmenu", gpui::Modifiers::default()), false),
            Some(CommandId::OpenMenu)
        );
        assert_eq!(
            command_for_event_on(&event("f10", gpui::Modifiers::default()), false),
            None
        );
    }

    #[test]
    fn mac_uses_platform_as_the_secondary_modifier_and_ctrl_tab_stays_ctrl() {
        let platform = gpui::Modifiers {
            platform: true,
            ..gpui::Modifiers::default()
        };
        let control = gpui::Modifiers {
            control: true,
            ..gpui::Modifiers::default()
        };
        assert_eq!(
            command_for_event_on(&event("z", platform), true),
            Some(CommandId::Undo)
        );
        assert_eq!(command_for_event_on(&event("z", control), true), None);
        assert_eq!(
            command_for_event_on(&event("z", control), false),
            Some(CommandId::Undo)
        );
        assert_eq!(command_for_event_on(&event("tab", control), true), None);
    }

    #[test]
    fn plain_keys_accept_only_unmodified_key_presses() {
        assert!(plain_key(&event("right", gpui::Modifiers::default())));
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
            assert!(!plain_key(&event("right", modifiers)));
        }
    }

    #[test]
    fn shift_and_unbound_keys_choose_the_expected_command() {
        let shift = gpui::Modifiers {
            shift: true,
            ..gpui::Modifiers::default()
        };
        assert_eq!(command_for_event_on(&event("f", shift), false), None);
        assert_eq!(
            command_for_event_on(&event("up", shift), false),
            Some(CommandId::Start)
        );
        assert_eq!(
            command_for_event_on(&event("left", shift), false),
            Some(CommandId::PreviousBranchingPoint)
        );
        assert_eq!(
            command_for_event_on(&event("q", gpui::Modifiers::default()), false),
            None
        );
    }
}
