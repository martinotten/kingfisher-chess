//! Helpers that translate workspace state into positions and tab labels.

use gpui::{App, WeakEntity};
use kingfisher_app::analyse_position::PositionPath;
use kingfisher_app::arrange_tabs::{ActivityKind, TabId, TabTitle};
use kingfisher_app::edit_game::EditedGame;
use kingfisher_domain::game_tree::Step;

use super::Workspace;
use super::report_problems::path_text;
use crate::edit_game::EditGameEvent;
use crate::translate_text::{Language, tr};

pub(super) fn defer_edit_event(
    weak: WeakEntity<Workspace>,
    tab_id: TabId,
    event: EditGameEvent,
    cx: &mut App,
) {
    super::start_workspace::defer_update(cx, weak, move |workspace, cx| {
        workspace.on_edit_event(tab_id, event, cx);
    });
}

pub(super) fn position_path_of(game: &EditedGame) -> Option<PositionPath> {
    let tree = game.tree();
    let mut moves = Vec::new();
    let mut node = game.selected();
    while let Some(item) = tree.node(node) {
        if let Some(parent) = item.parent() {
            match item.step()? {
                Step::Move(mv) => moves.push(mv),
                Step::Null => return None,
            }
            node = parent;
        } else {
            break;
        }
    }
    moves.reverse();
    let start = tree.start().position().clone();
    PositionPath::new(start, moves).ok()
}

pub(super) fn tab_display_name(workspace: &Workspace, tab_id: TabId, language: Language) -> String {
    let Some(tab) = workspace.tabs.tab(tab_id) else {
        return String::new();
    };
    title_text(language, &tab.title())
}

fn title_text(language: Language, title: &TabTitle) -> String {
    match title {
        TabTitle::Start => tr!(language, "tabs.start").to_owned(),
        TabTitle::NewGame => tr!(language, "tabs.new_game").to_owned(),
        TabTitle::Activity(ActivityKind::PlayEngine) => {
            tr!(language, "tabs.play_engine").to_owned()
        }
        TabTitle::Activity(ActivityKind::SolvePuzzles) => {
            tr!(language, "tabs.solve_puzzles").to_owned()
        }
        TabTitle::File { path, index } => file_title(language, path, *index),
        TabTitle::Database { path, .. } => path_text(path),
    }
}

fn file_title(language: Language, path: &std::path::Path, index: usize) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    let word = tr!(language, "tabs.game_word");
    format!("{name} {word} {}", index.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kingfisher_domain::edit_tree::{Edit, PlayPlace};
    use kingfisher_domain::game_tree::{GameTree, StartPosition, Step};
    use shakmaty::Chess;

    use super::*;

    #[test]
    fn title_text_formats_every_tab_kind() {
        assert_eq!(title_text(Language::English, &TabTitle::Start), "Start");
        assert_eq!(
            title_text(
                Language::English,
                &TabTitle::Activity(ActivityKind::PlayEngine)
            ),
            "Engine game"
        );
        assert_eq!(
            title_text(
                Language::German,
                &TabTitle::Activity(ActivityKind::PlayEngine)
            ),
            "Engine-Partie"
        );
        assert_eq!(
            title_text(Language::German, &TabTitle::NewGame),
            "Neues Spiel"
        );
        assert_eq!(
            title_text(
                Language::English,
                &TabTitle::File {
                    path: PathBuf::from("/games/a.pgn"),
                    index: 2
                }
            ),
            "a.pgn game 3"
        );
        assert_eq!(
            title_text(
                Language::English,
                &TabTitle::Database {
                    path: PathBuf::from("/db/archive.duckdb"),
                    game_id: 7
                }
            ),
            "/db/archive.duckdb"
        );
    }

    #[test]
    fn null_steps_have_no_analysis_position_path() {
        let mut tree = GameTree::new(StartPosition::standard());
        let mut editor = kingfisher_domain::edit_tree::Editor::new(tree);
        assert!(
            editor
                .apply(Edit::Play {
                    step: Step::Null,
                    place: PlayPlace::MainLine,
                })
                .is_ok()
        );
        tree = editor.into_tree();
        let mut game = EditedGame::from_tree(tree);
        game.go_to_path(&[0]);
        assert!(position_path_of(&game).is_none());
        let path = position_path_of(&EditedGame::new()).expect("start");
        assert_eq!(path.start(), &Chess::new());
    }
}
