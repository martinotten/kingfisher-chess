//! Visible tab titles in the selected language.

use std::path::Path;

use kingfisher_app::arrange_tabs::{ActivityKind, TabTitle};

use crate::translate_text::{Language, tr, tr_args};

/// The visible name of a tab.
pub(crate) fn title_label(language: Language, title: &TabTitle) -> String {
    match title {
        TabTitle::Named(name) => name.clone(),
        TabTitle::Start => tr!(language, "tabs.start").to_owned(),
        TabTitle::NewGame => tr!(language, "tabs.new_game").to_owned(),
        TabTitle::Activity(ActivityKind::PlayEngine) => {
            tr!(language, "tabs.play_engine").to_owned()
        }
        TabTitle::Activity(ActivityKind::SolvePuzzles) => {
            tr!(language, "tabs.solve_puzzles").to_owned()
        }
        TabTitle::Activity(ActivityKind::PracticeOpenings) => {
            tr!(language, "tabs.practice_openings").to_owned()
        }
        TabTitle::File { path, index } => file_title(language, path, *index),
        TabTitle::Players([white, black])
        | TabTitle::Database {
            players: Some([white, black]),
            ..
        } => format!("{white} – {black}"),
        TabTitle::Database { path, game_id, .. } => database_title(language, path, *game_id),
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
        .file_stem()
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn title_label_names_every_tab_kind() {
        assert_eq!(title_label(Language::English, &TabTitle::Start), "Start");
        assert_eq!(
            title_label(Language::German, &TabTitle::Named("Najdorf".into())),
            "Najdorf"
        );
        assert_eq!(
            title_label(
                Language::English,
                &TabTitle::Activity(ActivityKind::PlayEngine)
            ),
            "Engine game"
        );
        assert_eq!(
            title_label(
                Language::German,
                &TabTitle::Activity(ActivityKind::PlayEngine)
            ),
            "Engine-Partie"
        );
        assert_eq!(
            title_label(Language::German, &TabTitle::NewGame),
            "Neue Partie"
        );
        assert_eq!(
            title_label(
                Language::English,
                &TabTitle::File {
                    path: PathBuf::from("/games/a.pgn"),
                    index: 2
                }
            ),
            "a.pgn · game 3"
        );
    }

    #[test]
    fn games_are_named_after_their_players() {
        let players = ["Judit".to_owned(), "Garry".to_owned()];
        assert_eq!(
            title_label(Language::English, &TabTitle::Players(players)),
            "Judit – Garry"
        );
        assert_eq!(
            title_label(
                Language::English,
                &TabTitle::Database {
                    path: PathBuf::from("/db/archive.duckdb"),
                    game_id: 7,
                    players: None,
                }
            ),
            "archive · game 7"
        );
        assert_eq!(
            title_label(
                Language::English,
                &TabTitle::Database {
                    path: PathBuf::from("/db/archive.duckdb"),
                    game_id: 7,
                    players: Some(["Judit".to_owned(), "Garry".to_owned()]),
                }
            ),
            "Judit – Garry"
        );
    }
}
