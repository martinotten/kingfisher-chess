//! The commands that work everywhere in the window.

use gpui::Action;

use super::show_page::{Section, section_commands};
use crate::arrange_tabs::{CLOSE_TAB, RENAME_TAB};
use crate::assign_keys::{KeyCommand, NamedCommand, WINDOW_AREA};
use crate::translate_text::{Language, tr};

/// A command of the window, started by a key or the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WindowCommand {
    NewGame,
    NewTab,
    OpenFiles,
    PasteGame,
    Save,
    SaveAs,
    SaveIntoFile,
    SaveIntoDatabase,
    CloseTab,
    ReopenTab,
    MoveTabLeft,
    MoveTabRight,
    RenameTab,
    ToggleSidebar,
    FullScreen,
    /// Only a Mac hides whole programs.
    HideApp,
    /// Elsewhere the desktop has its own key.
    Minimize,
    Quit,
    Show(Section),
}

/// Runs a command of the window. Keys and the menu both send it.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = kingfisher, no_json)]
pub(super) struct RunCommand(pub(super) WindowCommand);

struct CommandSpec {
    command: WindowCommand,
    key: KeyCommand,
    mac_only: bool,
    name: fn(Language) -> &'static str,
}

const fn window_key(slug: &'static str, keys: &'static str) -> KeyCommand {
    KeyCommand {
        area: WINDOW_AREA,
        slug,
        keys,
    }
}

const COMMAND_TABLE: [CommandSpec; 18] = [
    CommandSpec {
        command: WindowCommand::NewGame,
        key: window_key("new-game", "Main+N"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.new_game"),
    },
    CommandSpec {
        command: WindowCommand::NewTab,
        key: window_key("new-tab", "Main+T"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.new_tab"),
    },
    CommandSpec {
        command: WindowCommand::OpenFiles,
        key: window_key("open-files", "Main+O"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.open"),
    },
    CommandSpec {
        command: WindowCommand::PasteGame,
        key: window_key("paste-game", "Main+Shift+V"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.paste"),
    },
    CommandSpec {
        command: WindowCommand::Save,
        key: window_key("save", "Main+S"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.save"),
    },
    CommandSpec {
        command: WindowCommand::SaveAs,
        key: window_key("save-as", "Main+Shift+S"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.save_as"),
    },
    CommandSpec {
        command: WindowCommand::SaveIntoFile,
        key: window_key("save-into-file", "Main+Alt+Shift+S"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.save_into_file"),
    },
    CommandSpec {
        command: WindowCommand::SaveIntoDatabase,
        key: window_key("save-into-database", "Main+Alt+S"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.save_into_database"),
    },
    CommandSpec {
        command: WindowCommand::CloseTab,
        key: CLOSE_TAB,
        mac_only: false,
        name: |language| tr!(language, "settings.keys.close_tab"),
    },
    CommandSpec {
        command: WindowCommand::ReopenTab,
        key: window_key("reopen-tab", "Main+Shift+T"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.reopen_tab"),
    },
    CommandSpec {
        command: WindowCommand::MoveTabLeft,
        key: window_key("move-tab-left", "Main+Shift+Left"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.move_tab_left"),
    },
    CommandSpec {
        command: WindowCommand::MoveTabRight,
        key: window_key("move-tab-right", "Main+Shift+Right"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.move_tab_right"),
    },
    CommandSpec {
        command: WindowCommand::RenameTab,
        key: RENAME_TAB,
        mac_only: false,
        name: |language| tr!(language, "settings.keys.rename_tab"),
    },
    CommandSpec {
        command: WindowCommand::ToggleSidebar,
        key: window_key("sidebar", "Main+Shift+B"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.sidebar"),
    },
    CommandSpec {
        command: WindowCommand::FullScreen,
        key: window_key("full-screen", "F11"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.full_screen"),
    },
    CommandSpec {
        command: WindowCommand::HideApp,
        key: window_key("hide-app", "Main+H"),
        mac_only: true,
        name: |language| tr!(language, "settings.keys.hide_app"),
    },
    CommandSpec {
        command: WindowCommand::Minimize,
        key: window_key("minimize", "Main+M"),
        mac_only: true,
        name: |language| tr!(language, "settings.keys.minimize"),
    },
    CommandSpec {
        command: WindowCommand::Quit,
        key: window_key("quit", "Main+Q"),
        mac_only: false,
        name: |language| tr!(language, "settings.keys.quit"),
    },
];

/// All commands of the window with their names, first the left bar.
pub(super) fn list_commands(
    language: Language,
    is_mac: bool,
) -> impl Iterator<Item = (WindowCommand, NamedCommand)> {
    let sections = section_commands(language);
    let sections = sections.map(|(section, named)| (WindowCommand::Show(section), named));
    let shown = COMMAND_TABLE
        .iter()
        .filter(move |spec| is_mac || !spec.mac_only);
    sections.chain(shown.map(move |spec| {
        let named = NamedCommand {
            name: (spec.name)(language),
            command: spec.key,
        };
        (spec.command, named)
    }))
}

/// The commands of the window for the list of keys.
pub(super) fn window_commands(language: Language, is_mac: bool) -> Vec<NamedCommand> {
    let commands = list_commands(language, is_mac);
    commands.map(|(_, named)| named).collect()
}
