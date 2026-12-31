//! Listing the commands of the window and its views with their keys.

use gpui::App;

use super::SettingValues;
use crate::assign_keys::{KeyChange, NamedCommand, key_row};
use crate::describe_settings::{Control, Row};
use crate::translate_text::{Language, tr};

/// The commands of one view.
struct Area {
    title: &'static str,
    commands: Vec<NamedCommand>,
}

/// The commands of the window and all views, in the order they are shown.
fn areas(window: Vec<NamedCommand>, language: Language) -> [Area; 6] {
    [
        Area {
            title: tr!(language, "settings.keys.window"),
            commands: window,
        },
        Area {
            title: tr!(language, "settings.keys.game"),
            commands: crate::edit_game::key_commands(language),
        },
        Area {
            title: tr!(language, "review.view.label"),
            commands: crate::review_game::key_commands(language),
        },
        Area {
            title: tr!(language, "page.play"),
            commands: crate::play_engine::key_commands(language),
        },
        Area {
            title: tr!(language, "page.puzzles"),
            commands: crate::solve_puzzles::key_commands(language),
        },
        Area {
            title: tr!(language, "practice.view.label"),
            commands: crate::practice_openings::key_commands(language),
        },
    ]
}

/// All commands that can have a key, starting with those of the window itself.
pub fn all_commands(window: Vec<NamedCommand>, language: Language) -> Vec<NamedCommand> {
    let areas = areas(window, language).into_iter();
    areas.flat_map(|area| area.commands).collect()
}

/// One row for every command, those with a fixed key last.
pub(super) fn shortcut_rows(values: &SettingValues<'_>, cx: &App) -> Vec<Row<KeyChange>> {
    let language = Language::current(cx);
    let areas = areas(values.window_commands.clone(), language).into_iter();
    let rows = areas.flat_map(|area| {
        let commands = area.commands.into_iter();
        commands.map(move |entry| key_row(entry, area.title, values.recording, cx))
    });
    let fixed = values.fixed_keys.iter().enumerate();
    let fixed = fixed.map(|(index, (name, key))| {
        let area = tr!(language, "settings.keys.window");
        Row::new(
            format!("key-fixed-{index}"),
            name,
            area,
            Control::Text(key.clone()),
        )
    });
    rows.chain(fixed).collect()
}
