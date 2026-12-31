//! Keyboard shortcuts section built directly from the existing command tables.

use gpui::App;

use crate::describe_settings::{Control, Row, Section};
use crate::translate_text::{Language, tr};

fn push_group(
    rows: &mut Vec<Row>,
    group: &str,
    language: Language,
    commands: impl IntoIterator<Item = (String, String)>,
    words: &[&str],
) {
    for (name, key) in commands {
        let index = rows.len();
        let display_key = if key.trim().is_empty() {
            tr!(language, "settings.key_unbound").to_owned()
        } else {
            key.clone()
        };
        let mut row = Row::new(
            format!("shortcut-{group}-{index}"),
            name.clone(),
            "",
            Control::Text { text: display_key },
        );
        let mut search = vec![group.to_owned(), name, key];
        search.extend(words.iter().map(|word| (*word).to_owned()));
        row.search_words = search;
        rows.push(row);
    }
}

fn styles(language: Language) -> Section {
    Section::new(
        "shortcuts",
        tr!(language, "settings.section.shortcuts"),
        tr!(language, "settings.section.shortcuts.description"),
    )
    .words(&[
        "keyboard",
        "shortcuts",
        "keys",
        "commands",
        "bindings",
        "tastatur",
        "kuerzel",
        "kürzel",
        "befehle",
    ])
    .with_resettable(false)
}

/// Builds the shortcut overview from the command tables of the views.
pub(super) fn shortcuts_section(cx: &App) -> Section {
    let language = Language::current(cx);
    let mut rows = Vec::new();
    push_group(
        &mut rows,
        "editor",
        language,
        crate::edit_game::shortcut_commands(language, cx)
            .into_iter()
            .map(|command| (command.name.to_owned(), command.key)),
        &["editor", "game", "partie"],
    );
    push_group(
        &mut rows,
        "analysis",
        language,
        crate::analyse_position::shortcut_commands(language)
            .into_iter()
            .map(|command| (command.name.to_owned(), command.key.to_owned())),
        &["analysis", "engine", "analyse"],
    );
    push_group(
        &mut rows,
        "play",
        language,
        crate::play_engine::shortcut_commands(language)
            .into_iter()
            .map(|command| (command.name.to_owned(), command.key.to_owned())),
        &["play", "spielen"],
    );
    push_group(
        &mut rows,
        "practice",
        language,
        crate::practice_openings::shortcut_commands(language)
            .into_iter()
            .map(|command| (command.name.to_owned(), command.key.to_owned())),
        &["practice", "repertoire", "training", "ueben", "üben"],
    );
    push_group(
        &mut rows,
        "puzzles",
        language,
        crate::solve_puzzles::shortcut_commands(language, cx)
            .into_iter()
            .map(|command| (command.name.to_owned(), command.key.to_owned())),
        &["puzzle", "puzzles", "raetsel", "rätsel"],
    );
    push_group(
        &mut rows,
        "review",
        language,
        crate::review_game::shortcut_commands(language)
            .into_iter()
            .map(|command| (command.name.to_owned(), command.key.to_owned())),
        &["review", "report", "bericht", "analyse"],
    );
    push_group(
        &mut rows,
        "engines",
        language,
        crate::install_engine::shortcut_commands(language, false)
            .into_iter()
            .map(|command| (command.name.to_owned(), command.key.to_owned())),
        &["engines", "engine", "catalogue", "katalog"],
    );
    let mut section = styles(language);
    section.rows = rows;
    section
}
