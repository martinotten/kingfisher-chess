//! Helpers that translate workspace state into positions and tab labels.

use gpui::{App, WeakEntity};
use kingfisher_app::analyse_position::PositionPath;
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::EditedGame;
use kingfisher_domain::game_tree::Step;

use super::Workspace;
use crate::arrange_tabs::title_label;
use crate::edit_game::EditGameEvent;
use crate::translate_text::Language;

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
    title_label(language, &tab.title())
}

#[cfg(test)]
mod tests {
    use kingfisher_domain::edit_tree::{Edit, PlayPlace};
    use kingfisher_domain::game_tree::{GameTree, StartPosition, Step};
    use shakmaty::Chess;

    use super::*;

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
        tree = editor.tree().clone();
        let mut game = EditedGame::from_tree(tree);
        game.go_to_path(&[0]);
        assert!(position_path_of(&game).is_none());
        let path = position_path_of(&EditedGame::new()).expect("start");
        assert_eq!(path.start(), &Chess::new());
    }
}
