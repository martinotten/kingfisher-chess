//! Helpers that translate workspace state into positions and tab labels.

use gpui::{App, WeakEntity};
use kingfisher_app::analyse_position::PositionPath;
use kingfisher_app::arrange_tabs::{TabId, TabTitle};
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
    match tab.title() {
        TabTitle::Start => tr!(language, "tabs.start").to_owned(),
        TabTitle::NewGame => tr!(language, "tabs.new_game").to_owned(),
        TabTitle::File { path, index } => file_title(language, &path, index),
        TabTitle::Database { path, .. } => path_text(&path),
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
