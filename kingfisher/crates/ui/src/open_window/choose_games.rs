//! Choosing among several games of files or of a pasted text.

use gpui::{AppContext as _, Context, Entity};
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::locate_game::{GameSummary, OpenedFile};
use kingfisher_domain::game_tree::{GameTree, Outcome};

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
    let event = match summary.event.as_str() {
        "?" => String::new(),
        event => event.to_owned(),
    };
    let result = match summary.result {
        Outcome::Unknown => String::new(),
        result => result.as_str().to_owned(),
    };
    ChooserRow {
        label: summary.label(),
        event,
        date: known_date(&summary.date).to_owned(),
        result,
        file_name: source.to_owned(),
        file_path: path.to_owned(),
    }
}

/// The date up to its first unknown part, such as `1990.05`.
fn known_date(date: &str) -> &str {
    let known = date.split('?').next().unwrap_or(date);
    known.trim_end_matches('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(event: &str, date: &str, result: Outcome) -> [String; 3] {
        let summary = GameSummary {
            index: 0,
            white: "Ada".to_owned(),
            black: "Bo".to_owned(),
            event: event.to_owned(),
            date: date.to_owned(),
            round: "?".to_owned(),
            result,
        };
        let row = chooser_row(&summary, "a.pgn", "/a.pgn");
        [row.event, row.date, row.result]
    }

    #[test]
    fn a_row_leaves_out_what_the_file_does_not_know() {
        let full = shown("Who wins? Cup", "1990.05.03", Outcome::Draw);
        assert_eq!(full, ["Who wins? Cup", "1990.05.03", "1/2-1/2"]);
        assert_eq!(shown("?", "????.??.??", Outcome::Unknown), ["", "", ""]);
        let month = shown("?", "1990.05.??", Outcome::WhiteWins);
        assert_eq!(month, ["", "1990.05", "1-0"]);
        assert_eq!(shown("", "1990.??.??", Outcome::Unknown), ["", "1990", ""]);
    }
}
