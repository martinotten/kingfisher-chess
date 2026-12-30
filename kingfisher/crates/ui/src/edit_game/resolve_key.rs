//! Keyboard commands of the game editor.

use gpui::{App, Context, Focusable, KeyDownEvent, Window};
use kingfisher_domain::edit_tree::Edit;

use super::{CommandId, EditGameView};
use crate::translate_text::Language;

fn secondary_command(key: &str, shift: bool) -> Option<CommandId> {
    if !key.eq_ignore_ascii_case("z") {
        return None;
    }
    Some(if shift {
        CommandId::Redo
    } else {
        CommandId::Undo
    })
}

fn plain_command(key: &str, shift: bool) -> Option<CommandId> {
    if shift {
        return None;
    }
    match key {
        "left" => Some(CommandId::Previous),
        "right" => Some(CommandId::Next),
        "up" => Some(CommandId::PreviousVariation),
        "down" => Some(CommandId::NextVariation),
        "home" => Some(CommandId::Start),
        "end" => Some(CommandId::End),
        "delete" => Some(CommandId::Delete),
        "1" => Some(CommandId::Glyph1),
        "2" => Some(CommandId::Glyph2),
        "3" => Some(CommandId::Glyph3),
        "4" => Some(CommandId::Glyph4),
        "5" => Some(CommandId::Glyph5),
        "6" => Some(CommandId::Glyph6),
        _ => None,
    }
}

fn letter_command(key: &str) -> Option<CommandId> {
    if key.eq_ignore_ascii_case("f") {
        Some(CommandId::Flip)
    } else if key.eq_ignore_ascii_case("c") {
        Some(CommandId::Comment)
    } else {
        None
    }
}

/// Maps a key event to an editor command.
pub(crate) fn command_for_event(event: &KeyDownEvent) -> Option<CommandId> {
    let key = event.keystroke.key.as_str();
    let modifiers = event.keystroke.modifiers;
    if modifiers.function || modifiers.alt {
        return None;
    }
    if modifiers.control || modifiers.platform {
        return secondary_command(key, modifiers.shift);
    }
    if key == "f10" {
        return modifiers.shift.then_some(CommandId::OpenMenu);
    }
    if key.eq_ignore_ascii_case("contextmenu") {
        return Some(CommandId::OpenMenu);
    }
    plain_command(key, modifiers.shift).or_else(|| letter_command(key))
}

fn plain_key(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    !modifiers.control && !modifiers.platform && !modifiers.alt && !modifiers.function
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
        if self.handle_menu_key(event, window, cx) {
            return;
        }
        if self.analysis_line_focused(window, cx)
            && matches!(event.keystroke.key.as_str(), "left" | "right")
        {
            return;
        }
        if self.board.read(cx).is_entering() && plain_key(event) {
            return;
        }
        let Some(id) = command_for_event(event) else {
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

    fn analysis_line_focused(&self, window: &Window, cx: &App) -> bool {
        let Some(view) = self.analysis_panel.clone() else {
            return false;
        };
        let Ok(panel) = view.downcast::<crate::analyse_position::AnalysisView>() else {
            return false;
        };
        panel.read(cx).line_focused(window, cx)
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
        if key == "enter" && (modifiers.control || modifiers.platform) {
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
        match id {
            CommandId::Comment => self.start_comment(window, cx),
            CommandId::OpenMenu => {
                if let Some(node) = selected {
                    self.open_context_menu(
                        super::ContextMenuRequest {
                            node,
                            x: 24.0,
                            y: 96.0,
                        },
                        window,
                        cx,
                    );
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
        let mut edit = Some(edit(node));
        self.update_result(cx, |game| {
            if let Some(edit) = edit.take() {
                game.apply(edit).map(|_| ())
            } else {
                Ok(())
            }
        });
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
        let Some(glyph) = super::resolve_command::glyph_for_command(id) else {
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
            _ => {}
        });
    }
}
