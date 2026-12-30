//! Global workspace shortcuts and dialog escape handling.

use gpui::{Context, KeyDownEvent, Modifiers, Window};

use super::Workspace;
use crate::open_game::ChooserEvent;

impl Workspace {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if self.dialog.is_some() {
            if key == "escape" {
                window.prevent_default();
                cx.stop_propagation();
                self.handle_dialog_choice("cancel", cx);
            }
            return;
        }
        if self.chooser.is_some() {
            if key == "escape" {
                window.prevent_default();
                cx.stop_propagation();
                self.on_chooser_event(ChooserEvent::Cancel, cx);
            }
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.function || modifiers.alt {
            return;
        }
        if self.handle_modified_key(key, modifiers, cx) {
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn handle_modified_key(
        &mut self,
        key: &str,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        let primary = modifiers.control || modifiers.platform;
        if !primary {
            return false;
        }
        if key.eq_ignore_ascii_case("tab") {
            self.cycle_tab(modifiers.shift, cx);
            return true;
        }
        if let Some(position) = digit_position(key) {
            self.activate_position(position, cx);
            return true;
        }
        self.handle_letter_shortcut(key, modifiers, cx)
    }

    fn cycle_tab(&mut self, backwards: bool, cx: &mut Context<Self>) {
        if backwards {
            self.previous_tab(cx);
        } else {
            self.next_tab(cx);
        }
    }

    fn handle_letter_shortcut(
        &mut self,
        key: &str,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        match key.to_ascii_lowercase().as_str() {
            "n" if !modifiers.shift => self.new_game(cx),
            "o" if !modifiers.shift => self.prompt_open_files(cx),
            "s" => self.save_active(modifiers.shift, cx),
            "w" if !modifiers.shift => self.close_active_tab(cx),
            "q" if !modifiers.shift => self.begin_quit(cx),
            "t" if modifiers.shift => self.reopen_closed_tab(cx),
            "left" if modifiers.shift => self.nudge_active_tab(-1, cx),
            "right" if modifiers.shift => self.nudge_active_tab(1, cx),
            _ => return false,
        }
        true
    }
}

fn digit_position(key: &str) -> Option<usize> {
    let digit = key.parse::<usize>().ok()?;
    (1..=9).contains(&digit).then_some(digit.saturating_sub(1))
}
