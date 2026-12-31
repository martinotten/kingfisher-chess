//! Choosing among several games of files or of a pasted text.

use gpui::{AppContext as _, Context, Entity};
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::locate_game::{GameSummary, OpenedFile};
use kingfisher_domain::game_tree::GameTree;

use super::Workspace;
use super::show_overlay::Overlay;
use crate::open_game::{ChooserEvent, ChooserRow, GameChooserView};
use crate::translate_text::{Language, tr};

/// The offered games, in the order of the rows.
pub(super) struct ChooserState {
    games: Vec<OfferedGame>,
    pub(super) view: Entity<GameChooserView>,
}

#[derive(Clone)]
enum OfferedGame {
    InFile { file: OpenedFile, index: usize },
    Pasted(Box<GameTree>),
}

impl Workspace {
    pub(super) fn choose_from_files(&mut self, files: &[OpenedFile], cx: &mut Context<Self>) {
        let (mut rows, mut games) = (Vec::new(), Vec::new());
        for file in files {
            let path = super::report_problems::path_text(file.path());
            let name = file.path().file_name().and_then(|name| name.to_str());
            let name = name.unwrap_or(&path);
            for summary in file.games() {
                rows.push(chooser_row(summary, name, &path));
                games.push(OfferedGame::InFile {
                    file: file.clone(),
                    index: summary.index,
                });
            }
        }
        self.show_chooser(rows, games, cx);
    }

    pub(super) fn choose_from_text(&mut self, trees: Vec<GameTree>, cx: &mut Context<Self>) {
        let source = tr!(Language::current(cx), "paste.source");
        let rows = trees.iter().enumerate().map(|(index, tree)| {
            let summary = GameSummary::of_tags(index, tree.tags());
            chooser_row(&summary, source, source)
        });
        let rows = rows.collect();
        let games = trees
            .into_iter()
            .map(|tree| OfferedGame::Pasted(Box::new(tree)))
            .collect();
        self.show_chooser(rows, games, cx);
    }

    fn show_chooser(
        &mut self,
        rows: Vec<ChooserRow>,
        games: Vec<OfferedGame>,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let handler = move |event, cx: &mut gpui::App| {
            super::start_workspace::defer_update(cx, weak.clone(), move |workspace, cx| {
                workspace.on_chooser_event(event, cx);
            });
        };
        let view = cx.new(|cx| GameChooserView::new(rows, cx));
        view.update(cx, |view, _| view.set_event_handler(handler));
        self.show_overlay(Overlay::Choose(ChooserState { games, view }), cx);
    }

    pub(super) fn on_chooser_event(&mut self, event: ChooserEvent, cx: &mut Context<Self>) {
        let Some(Overlay::Choose(state)) = self.close_overlay(cx) else {
            return;
        };
        let chosen = match event {
            ChooserEvent::Cancel => Vec::new(),
            ChooserEvent::Choose(chosen) => chosen,
        };
        for index in chosen {
            match state.games.get(index).cloned() {
                Some(OfferedGame::InFile { file, index }) => {
                    self.open_game_from_file(file, index, cx);
                }
                Some(OfferedGame::Pasted(tree)) => {
                    self.open_game_tab(EditedGame::from_tree(*tree), cx);
                }
                None => {}
            }
        }
    }
}

fn chooser_row(summary: &GameSummary, source: &str, path: &str) -> ChooserRow {
    ChooserRow {
        label: summary.label(),
        event: summary.event.clone(),
        date: summary.date.clone(),
        result: summary.result.as_str().to_owned(),
        file_name: source.to_owned(),
        file_path: path.to_owned(),
    }
}
