//! Visible tab titles in the selected language.

use std::path::Path;

use kingfisher_app::arrange_tabs::{ActivityKind, TabTitle};

use super::TabBarItem;
use crate::translate_text::{Language, tr, tr_args};

pub(super) fn title_label(language: Language, item: &TabBarItem) -> String {
    match &item.title {
        TabTitle::Start => tr!(language, "tabs.start").to_owned(),
        TabTitle::NewGame => tr!(language, "tabs.new_game").to_owned(),
        TabTitle::Activity(ActivityKind::PlayEngine) => {
            tr!(language, "tabs.play_engine").to_owned()
        }
        TabTitle::Activity(ActivityKind::SolvePuzzles) => {
            tr!(language, "tabs.solve_puzzles").to_owned()
        }
        TabTitle::File { path, index } => file_title(language, path, *index),
        TabTitle::Database { path, game_id } => database_title(language, path, *game_id),
    }
}

fn file_title(language: Language, path: &Path, index: usize) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    let number = (index.saturating_add(1)).to_string();
    tr_args!(
        language,
        "tabs.file_title",
        "name" => name,
        "number" => number
    )
}

fn database_title(language: Language, path: &Path, game_id: u64) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    let number = game_id.to_string();
    tr_args!(
        language,
        "tabs.database_title",
        "name" => name,
        "number" => number
    )
}
