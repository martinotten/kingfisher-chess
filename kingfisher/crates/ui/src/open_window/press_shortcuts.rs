//! Global workspace shortcuts and dialog escape handling.

use gpui::{Context, KeyDownEvent, Modifiers, Window};

use super::Workspace;
use super::show_page::{section_for_key, section_shortcuts};
use crate::show_settings::Shortcut;
use crate::translate_text::{Language, shortcut_text, tr};

/// The keys of the window itself, for the list on the settings page.
pub(super) fn window_shortcuts(language: Language, is_mac: bool) -> Vec<Shortcut> {
    let named = [
        (tr!(language, "settings.keys.new_game"), "N"),
        (tr!(language, "settings.keys.new_tab"), "T"),
        (tr!(language, "settings.keys.open"), "O"),
        (tr!(language, "settings.keys.paste"), "Shift+V"),
        (tr!(language, "settings.keys.save"), "S"),
        (tr!(language, "settings.keys.save_as"), "Shift+S"),
        (tr!(language, "settings.keys.close_tab"), "W"),
        (tr!(language, "settings.keys.reopen_tab"), "Shift+T"),
        (tr!(language, "settings.keys.tab_number"), "1 … 9"),
        (
            tr!(language, "settings.keys.move_tab"),
            "Shift+Left, Shift+Right",
        ),
        (tr!(language, "settings.keys.sidebar"), "Shift+B"),
        (tr!(language, "settings.keys.quit"), "Q"),
    ];
    let cycling = [
        (tr!(language, "settings.keys.next_tab"), "Tab"),
        (tr!(language, "settings.keys.previous_tab"), "Shift+Tab"),
    ];
    let rename = Shortcut {
        name: tr!(language, "settings.keys.rename_tab"),
        key: "F2".to_owned(),
    };
    let named = named.map(|(name, key)| Shortcut {
        name,
        key: shortcut_text(language, is_mac, key),
    });
    // Tabs are cycled with Ctrl on every system.
    let cycling = cycling.map(|(name, key)| Shortcut {
        name,
        key: shortcut_text(language, false, key),
    });
    section_shortcuts(language, is_mac)
        .chain(named)
        .chain(cycling)
        .chain([rename])
        .collect()
}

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
        if self.overlay.is_some() {
            if key == "escape" {
                window.prevent_default();
                cx.stop_propagation();
                self.close_overlay(cx);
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
        if key == "f2" && !modifiers.modified() && self.tabs_shown() {
            self.rename_active_tab(cx);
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
            _ if modifiers.shift => return false,
            _ => return self.handle_section_key(&key, false, cx),
        }
        true
    }

    fn handle_section_key(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let Some(section) = section_for_key(key, shift) else {
            return false;
        };
        self.show_section(section, cx);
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
            "v" => self.ask_for_pasted_game(cx),
            "left" | "right" if !self.tabs_shown() => {}
            "left" => self.nudge_active_tab(-1, cx),
            "right" => self.nudge_active_tab(1, cx),
            _ => return self.handle_section_key(key, true, cx),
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
