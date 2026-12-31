//! Listing the keys of the window and its views.

use gpui::App;

use crate::describe_settings::{Control, Row};
use crate::translate_text::{Language, tr};

/// A command that has a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// Translated name of the command.
    pub name: &'static str,
    /// Its key, empty when it has none.
    pub key: String,
}

/// All keys, starting with those of the window itself.
pub(super) fn shortcut_rows<C>(window: Vec<Shortcut>, language: Language, cx: &App) -> Vec<Row<C>> {
    let game = crate::edit_game::shortcut_commands(language, cx)
        .into_iter()
        .map(|command| (command.name, command.key));
    let play = crate::play_engine::shortcut_commands(language)
        .into_iter()
        .map(|command| (command.name, command.key.to_owned()));
    let puzzles = crate::solve_puzzles::shortcut_commands(language, cx)
        .into_iter()
        .map(|command| (command.name, command.key.to_owned()));
    let practice = crate::practice_openings::shortcut_commands(language)
        .into_iter()
        .map(|command| (command.name, command.key.to_owned()));
    let review = crate::review_game::shortcut_commands(language)
        .into_iter()
        .map(|command| (command.name, command.key.to_owned()));
    let window = window.into_iter().map(|entry| (entry.name, entry.key));
    area("window", tr!(language, "settings.keys.window"), window)
        .chain(area("game", tr!(language, "settings.keys.game"), game))
        .chain(area("review", tr!(language, "review.view.label"), review))
        .chain(area("play", tr!(language, "page.play"), play))
        .chain(area("puzzles", tr!(language, "page.puzzles"), puzzles))
        .chain(area(
            "practice",
            tr!(language, "practice.view.label"),
            practice,
        ))
        .collect()
}

fn area<C>(
    id: &'static str,
    title: &'static str,
    commands: impl Iterator<Item = (&'static str, String)>,
) -> impl Iterator<Item = Row<C>> {
    commands
        .filter(|(_, key)| !key.is_empty())
        .enumerate()
        .map(move |(index, (name, key))| {
            Row::new(format!("key-{id}-{index}"), name, title, Control::Text(key))
        })
}
