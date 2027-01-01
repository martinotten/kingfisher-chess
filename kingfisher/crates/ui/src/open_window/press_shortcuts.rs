//! Running the commands of the window, and the few keys that never change.

use gpui::{Context, KeyDownEvent, Modifiers, Window};

use super::Workspace;
use super::list_commands::{RunCommand, WindowCommand};
use crate::translate_text::{Language, shortcut_text, tr};

/// The keys that go from tab to tab. They stay the same, so the settings only show them.
pub(super) fn fixed_keys(language: Language, is_mac: bool) -> [(&'static str, String); 3] {
    // Tabs are cycled with Ctrl on every system.
    let control = |key| shortcut_text(language, false, key);
    [
        (
            tr!(language, "settings.keys.tab_number"),
            shortcut_text(language, is_mac, "1 … 9"),
        ),
        (tr!(language, "settings.keys.next_tab"), control("Tab")),
        (
            tr!(language, "settings.keys.previous_tab"),
            control("Shift+Tab"),
        ),
    ]
}

impl Workspace {
    /// Runs a command of the window. Questions and other overlays come first.
    pub(super) fn on_command(
        &mut self,
        action: &RunCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.init_done || self.dialogs.dialog.is_some() || self.overlay.is_some() {
            cx.propagate();
            return;
        }
        match action.0 {
            WindowCommand::NewGame => {
                self.show_tabs(cx);
                self.new_game(cx);
            }
            WindowCommand::NewTab => {
                self.show_tabs(cx);
                self.new_tab(cx);
            }
            WindowCommand::ReopenTab => {
                self.show_tabs(cx);
                self.reopen_closed_tab(cx);
            }
            WindowCommand::OpenFiles => self.prompt_open_files(cx),
            WindowCommand::PasteGame => self.ask_for_pasted_game(cx),
            WindowCommand::ToggleSidebar => self.toggle_sidebar(cx),
            WindowCommand::FullScreen => window.toggle_fullscreen(),
            WindowCommand::HideApp => cx.hide(),
            WindowCommand::Minimize => window.minimize_window(),
            WindowCommand::Quit => self.begin_quit(cx),
            WindowCommand::Show(section) => self.show_section(section, cx),
            command => self.run_tab_command(command, cx),
        }
    }

    /// The tab behind another page must not change unseen.
    fn run_tab_command(&mut self, command: WindowCommand, cx: &mut Context<Self>) {
        if !self.tabs_shown() {
            return;
        }
        match command {
            WindowCommand::Save => self.save_active(false, cx),
            WindowCommand::SaveAs => self.save_active(true, cx),
            WindowCommand::SaveIntoFile => self.ask_for_collection(cx),
            WindowCommand::SaveIntoDatabase => self.ask_for_database(cx),
            WindowCommand::CloseTab => self.close_active_tab(cx),
            WindowCommand::MoveTabLeft => self.nudge_active_tab(-1, cx),
            WindowCommand::MoveTabRight => self.nudge_active_tab(1, cx),
            WindowCommand::RenameTab => self.rename_active_tab(cx),
            _ => {}
        }
    }

    pub(super) fn on_key_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.init_done || self.record_key(event, window, cx) {
            return;
        }
        if self.dialogs.dialog.is_some() || self.overlay.is_some() {
            self.leave_question(event, window, cx);
            return;
        }
        if self.go_to_tab(event, cx) {
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn leave_question(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "escape" {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        if self.dialogs.dialog.is_some() {
            self.handle_dialog_choice("cancel", cx);
        } else {
            self.close_overlay(cx);
        }
    }

    /// Goes to a tab by its number or to the next one.
    fn go_to_tab(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if modifiers.function {
            return false;
        }
        if cycles_tabs(key, modifiers) {
            self.show_tabs(cx);
            if modifiers.shift {
                self.previous_tab(cx);
            } else {
                self.next_tab(cx);
            }
            return true;
        }
        let alt = modifiers.alt && !modifiers.control && !modifiers.platform;
        let held = (modifiers.secondary(cx) || alt) && !modifiers.shift;
        let Some(digit) = digit_number(key).filter(|_| held) else {
            return false;
        };
        self.show_tabs(cx);
        self.activate_digit(digit, cx);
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
