//! Opening puzzle tabs, switching their screens and handing over games.

use std::sync::Arc;

use gpui::{Context, Entity};
use kingfisher_app::arrange_tabs::TabContent;
use kingfisher_app::edit_game::{EditedGame, GameOrigin, Orientation};
use kingfisher_app::import_puzzles::{ImportPuzzlesFlow, ImportTabPhase};
use kingfisher_app::play_sound::SoundChoice;
use kingfisher_app::solve_puzzles::{PuzzleAction, SolvePuzzles};
use shakmaty::Color;

use super::super::Workspace;
use super::super::report_problems::store_reset_problem;
use super::{PuzzleLink, PuzzleScreen, PuzzleState};
use crate::import_puzzles::{ImportPuzzlesEvent, ImportPuzzlesView};
use crate::solve_puzzles::SolvePuzzlesEvent;
use crate::translate_text::{Language, tr};

impl Workspace {
    pub(super) fn create_puzzle_state(&mut self, cx: &mut Context<Self>) -> PuzzleState {
        let puzzles = &self.services.puzzles;
        let store = Arc::clone(&self.services.workspace.choices);
        let import =
            ImportPuzzlesFlow::new(Arc::clone(&puzzles.importer), Arc::clone(&puzzles.lists));
        let mut flow = SolvePuzzles::new(
            Arc::clone(&puzzles.databases),
            Arc::clone(&puzzles.sessions),
        )
        .with_store(Arc::clone(&store));
        if flow.load_settings(store.as_ref()).replaced {
            let language = Language::current(cx);
            let name = tr!(language, "store.name.puzzle_settings");
            self.emit_problem(store_reset_problem(language, name), cx);
        }
        PuzzleState {
            flow,
            import,
            screen: PuzzleScreen::Solve,
            requested: None,
            visible: false,
            closed: false,
        }
    }

    /// Continues with the last database unless another tab has it open.
    pub(super) fn open_last_puzzles(&mut self, link: &PuzzleLink, cx: &mut Context<Self>) {
        let last = link.lock().flow.settings().last_database.clone();
        if let Some(path) = last.filter(|path| self.activity_using(path).is_none()) {
            drop(self.apply_puzzle_action(link, PuzzleAction::OpenDatabase(path), cx));
        }
    }

    fn show_puzzle_screen(
        &mut self,
        link: &PuzzleLink,
        screen: PuzzleScreen,
        cx: &mut Context<Self>,
    ) {
        link.lock().screen = screen;
        if let Some(activity) = self.activities.get_mut(&link.tab_id) {
            activity.reload(cx);
        }
        self.focus_active(cx);
        cx.notify();
    }

    /// Leaves the import screen, with the imported database unless it is open already.
    fn finish_puzzle_import(&mut self, link: &PuzzleLink, cx: &mut Context<Self>) {
        let imported = {
            let state = link.lock();
            let import = state.import.snapshot();
            let succeeded = matches!(import.phase, ImportTabPhase::Succeeded(_));
            let target = import.target.clone().filter(|_| succeeded);
            target.filter(|path| state.requested.as_ref() != Some(path))
        };
        if let Some(path) = imported {
            drop(self.apply_puzzle_action(link, PuzzleAction::OpenDatabase(path), cx));
        }
        self.show_puzzle_screen(link, PuzzleScreen::Solve, cx);
    }

    fn open_puzzle_game(&mut self, link: &PuzzleLink, pgn: &str, cx: &mut Context<Self>) {
        let solver = link
            .lock()
            .flow
            .snapshot()
            .board
            .as_ref()
            .map(|board| board.solver);
        let parsed = kingfisher_domain::parse_pgn::parse_game(pgn);
        let mut game = EditedGame::from_restored(parsed.tree, GameOrigin::New, true);
        game.set_orientation(match solver {
            Some(Color::Black) => Orientation::Black,
            _ => Orientation::White,
        });
        let opened = self
            .tabs
            .open_beside(link.tab_id, TabContent::game(game), true);
        if opened.is_ok() {
            self.refresh_active_view(cx);
            self.focus_active(cx);
            self.after_tabs_changed(cx);
        }
    }

    pub(super) fn on_solve_event(
        &mut self,
        link: &PuzzleLink,
        event: SolvePuzzlesEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            SolvePuzzlesEvent::ImportList => {
                self.show_puzzle_screen(link, PuzzleScreen::Import, cx);
            }
            SolvePuzzlesEvent::MovePlayed { san } => self.play_sound(SoundChoice::for_move(&san)),
            SolvePuzzlesEvent::ChooseDatabase => self.choose_puzzle_database(link, cx),
            SolvePuzzlesEvent::OpenGame { pgn } => self.open_puzzle_game(link, &pgn, cx),
        }
    }

    pub(super) fn on_import_event(
        &mut self,
        link: &PuzzleLink,
        sent: (Entity<ImportPuzzlesView>, ImportPuzzlesEvent),
        cx: &mut Context<Self>,
    ) {
        let (view, event) = sent;
        match event {
            ImportPuzzlesEvent::DownloadList => self.choose_download_target(link, cx),
            ImportPuzzlesEvent::ChooseSource => self.choose_import_source(view, cx),
            ImportPuzzlesEvent::ChooseTarget => self.choose_import_target(view, cx),
            ImportPuzzlesEvent::SolvePuzzles => self.finish_puzzle_import(link, cx),
        }
    }
}
