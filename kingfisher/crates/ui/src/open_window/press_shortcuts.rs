//! Global workspace shortcuts and dialog escape handling.

use gpui::{Context, KeyDownEvent, Modifiers, Window};

use super::Workspace;
use super::show_page::section_for_letter;
use crate::open_game::ChooserEvent;

impl Workspace {
    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.init_done {
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.dialogs.dialog.is_some() {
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
        if modifiers.function {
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
        if cycles_tabs(key, modifiers) {
            self.show_tabs(cx);
            self.cycle_tab(modifiers.shift, cx);
            return true;
        }
        let primary = modifiers.secondary(cx);
        if let Some(digit) = digit_number(key) {
            let alt_digit = modifiers.alt && !modifiers.control && !modifiers.platform;
            if (primary || alt_digit) && !modifiers.shift {
                self.show_tabs(cx);
                self.activate_digit(digit, cx);
                return true;
            }
            return false;
        }
        if !primary {
            return false;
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
        let key = key.to_ascii_lowercase();
        if self.handle_shift_shortcut(&key, modifiers.shift, cx) {
            return true;
        }
        match key.as_str() {
            "n" if !modifiers.shift => {
                self.show_tabs(cx);
                self.new_game(cx);
            }
            "t" if !modifiers.shift => {
                self.show_tabs(cx);
                self.new_tab(cx);
            }
            "o" if !modifiers.shift => self.prompt_open_files(cx),
            "q" if !modifiers.shift => self.begin_quit(cx),
            // The tab behind another page must not change unseen.
            "s" | "w" if !self.tabs_shown() => {}
            "s" => self.save_active(modifiers.shift, cx),
            "w" if !modifiers.shift => self.close_active_tab(cx),
            _ => return false,
        }
        true
    }

    fn handle_shift_shortcut(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        if !shift {
            return false;
        }
        match key {
            "t" => {
                self.show_tabs(cx);
                self.reopen_closed_tab(cx);
            }
            "b" => self.toggle_sidebar(cx),
            "left" | "right" if !self.tabs_shown() => {}
            "left" => self.nudge_active_tab(-1, cx),
            "right" => self.nudge_active_tab(1, cx),
            _ => match section_for_letter(key) {
                Some(section) => self.show_section(section, cx),
                None => return false,
            },
        }
        true
    }
}

fn digit_number(key: &str) -> Option<usize> {
    let digit = key.parse::<usize>().ok()?;
    (1..=9).contains(&digit).then_some(digit)
}

fn cycles_tabs(key: &str, modifiers: Modifiers) -> bool {
    key.eq_ignore_ascii_case("tab") && modifiers.control
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_map_to_one_based_tab_numbers_and_reject_other_keys() {
        assert_eq!(digit_number("1"), Some(1));
        assert_eq!(digit_number("9"), Some(9));
        assert_eq!(digit_number("0"), None);
        assert_eq!(digit_number("10"), None);
        assert_eq!(digit_number("a"), None);
    }

    #[test]
    fn ctrl_tab_cycles_everywhere_but_cmd_tab_does_not() {
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::none()
        };
        let cmd = Modifiers {
            platform: true,
            ..Modifiers::none()
        };
        assert!(cycles_tabs("tab", ctrl));
        assert!(cycles_tabs("TAB", ctrl));
        assert!(!cycles_tabs("tab", cmd));
        assert!(!cycles_tabs("o", ctrl));
    }
}
