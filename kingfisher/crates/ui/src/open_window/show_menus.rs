//! The menu bar of the system. Only a Mac shows it.

use gpui::{Action, App, Context, Keystroke, Menu, MenuItem, OsAction, Window};
use kingfisher_app::arrange_tabs::Page;

use super::Workspace;
use super::list_commands::{RunCommand, WindowCommand, list_commands};
use super::show_page::{Section, section_commands};
use crate::translate_text::{Language, tr};

/// Presses a key of the focused text field or view. The menu offers what the keys do.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = kingfisher, no_json)]
pub(super) struct PressKey(pub(super) &'static str);

/// Replaces the menu bar, after the language or a key changed.
pub(super) fn show_menus(cx: &App) {
    let language = Language::current(cx);
    let settings = WindowCommand::Show(Section::Page(Page::Settings));
    let app = [
        Some(settings),
        None,
        Some(WindowCommand::HideApp),
        None,
        Some(WindowCommand::Quit),
    ];
    let file = [
        Some(WindowCommand::NewGame),
        Some(WindowCommand::NewTab),
        Some(WindowCommand::OpenFiles),
        Some(WindowCommand::PasteGame),
        None,
        Some(WindowCommand::Save),
        Some(WindowCommand::SaveAs),
        Some(WindowCommand::SaveIntoFile),
        Some(WindowCommand::SaveIntoDatabase),
        None,
        Some(WindowCommand::CloseTab),
        Some(WindowCommand::ReopenTab),
    ];
    let window = [
        Some(WindowCommand::Minimize),
        Some(WindowCommand::FullScreen),
        None,
        Some(WindowCommand::RenameTab),
        Some(WindowCommand::MoveTabLeft),
        Some(WindowCommand::MoveTabRight),
    ];
    cx.set_menus([
        command_menu("Kingfisher", &app, language),
        command_menu(tr!(language, "menu.file"), &file, language),
        Menu::new(tr!(language, "menu.edit")).items(edit_items(language)),
        command_menu(
            tr!(language, "menu.view"),
            &view_commands(language),
            language,
        ),
        command_menu(tr!(language, "menu.window"), &window, language),
    ]);
}

/// The left bar and its pages; the settings are in the first menu.
fn view_commands(language: Language) -> Vec<Option<WindowCommand>> {
    let pages = section_commands(language).map(|(section, _)| section);
    let pages = pages.filter(|section| *section != Section::Page(Page::Settings));
    let start = [Some(WindowCommand::ToggleSidebar), None];
    let pages = pages.map(|section| Some(WindowCommand::Show(section)));
    start.into_iter().chain(pages).collect()
}

/// A menu of window commands; `None` stands for a line between them.
fn command_menu(name: &'static str, items: &[Option<WindowCommand>], language: Language) -> Menu {
    let item = |command: &Option<WindowCommand>| match command {
        Some(command) => MenuItem::action(command_name(*command, language), RunCommand(*command)),
        None => MenuItem::separator(),
    };
    Menu::new(name).items(items.iter().map(item))
}

fn command_name(command: WindowCommand, language: Language) -> &'static str {
    let mut commands = list_commands(language, true);
    let found = commands.find(|(listed, _)| *listed == command);
    found.map_or("", |(_, named)| named.name)
}

fn edit_items(language: Language) -> [MenuItem; 8] {
    let item = |name, key, action| MenuItem::os_action(name, PressKey(key), action);
    [
        item(tr!(language, "menu.undo"), "secondary-z", OsAction::Undo),
        item(
            tr!(language, "menu.redo"),
            "secondary-shift-z",
            OsAction::Redo,
        ),
        MenuItem::separator(),
        item(tr!(language, "menu.cut"), "secondary-x", OsAction::Cut),
        item(tr!(language, "menu.copy"), "secondary-c", OsAction::Copy),
        item(tr!(language, "menu.paste"), "secondary-v", OsAction::Paste),
        MenuItem::separator(),
        item(
            tr!(language, "menu.select_all"),
            "secondary-a",
            OsAction::SelectAll,
        ),
    ]
}

impl Workspace {
    /// Gives a key of the edit menu to whatever has the focus.
    pub(super) fn on_menu_key(
        &mut self,
        action: &PressKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(key) = Keystroke::parse_with_os(action.0, cx.platform_info().os) else {
            return;
        };
        // The key reaches this view again, so it has to wait until this change is over.
        window.defer(cx, move |window, cx| {
            window.dispatch_keystroke(key, cx);
        });
    }
}
