//! Opening, selecting and handing over puzzle activity tabs.

use gpui::{App, Context};
use kingfisher_app::arrange_tabs::{ActivityKind, Page, TabContent};
use kingfisher_app::edit_game::{EditedGame, GameOrigin, Orientation};
use kingfisher_app::import_puzzles::ImportTabPhase;
use kingfisher_app::solve_puzzles::PuzzleAction;
use shakmaty::Color;

use super::super::report_problems::store_reset_problem;
use super::super::Workspace;
use super::{PuzzleActivity, PuzzleLink, PuzzleScreen, lock};
use crate::import_puzzles::ImportPuzzlesEvent;
use crate::solve_puzzles::SolvePuzzlesEvent;
use crate::translate_text::{Language, tr};

impl Workspace {
    pub(super) fn emit_puzzle_settings_reset(&mut self, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let name = tr!(language, "store.name.puzzle_settings");
        let problem = store_reset_problem(language, name);
        self.emit_problem(problem, cx);
    }

    pub(in crate::open_window) fn open_solve_puzzles(&mut self, cx: &mut Context<Self>) {
        let tab_id = match self.active_start_tab_for_puzzles() {
            Some(id) => {
                drop(
                    self.tabs
                        .replace_content(id, TabContent::Activity(ActivityKind::SolvePuzzles)),
                );
                id
            }
            None => self
                .tabs
                .open_new(TabContent::Activity(ActivityKind::SolvePuzzles)),
        };
        self.create_puzzle_activity(tab_id, cx);
        self.reveal_puzzle_activity(tab_id, cx);
    }

    pub(in crate::open_window) fn show_solve_puzzles(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active().filter(|id| self.is_solve_tab(*id)) {
            self.reveal_puzzle_activity(id, cx);
            return;
        }
        let existing = self.tabs.tabs().iter().find_map(|tab| {
            matches!(
                tab.content(),
                TabContent::Activity(ActivityKind::SolvePuzzles)
            )
            .then_some(tab.id())
        });
        if let Some(id) = existing {
            self.reveal_puzzle_activity(id, cx);
            return;
        }
        self.open_solve_puzzles(cx);
    }

    fn active_start_tab_for_puzzles(&self) -> Option<kingfisher_app::arrange_tabs::TabId> {
        self.tabs.active().filter(|id| {
            self.tabs
                .tab(*id)
                .is_some_and(|tab| matches!(tab.content(), TabContent::Start))
        })
    }

    fn is_solve_tab(&self, tab_id: kingfisher_app::arrange_tabs::TabId) -> bool {
        self.tabs.tab(tab_id).is_some_and(|tab| {
            matches!(
                tab.content(),
                TabContent::Activity(ActivityKind::SolvePuzzles)
            )
        })
    }

    pub(in crate::open_window) fn create_puzzle_activity(
        &mut self,
        tab_id: kingfisher_app::arrange_tabs::TabId,
        cx: &mut Context<Self>,
    ) {
        if self.activities.contains_key(&tab_id) {
            return;
        }
        let reopen = !self.tabs.tabs().iter().any(|tab| {
            tab.id() != tab_id
                && matches!(
                    tab.content(),
                    TabContent::Activity(ActivityKind::SolvePuzzles)
                )
                && self.activities.contains_key(&tab.id())
        });
        let activity = PuzzleActivity::open(tab_id, self, reopen, cx);
        self.activities.insert(tab_id, Box::new(activity));
    }

    fn reveal_puzzle_activity(
        &mut self,
        tab_id: kingfisher_app::arrange_tabs::TabId,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.active() != Some(tab_id) {
            drop(self.tabs.activate(tab_id));
        }
        if self.pages.page() != Page::Board {
            self.finish_active_comment(cx);
            self.pages.show(Page::Board);
        }
        self.ensure_activity(tab_id, cx);
        self.sync_tabs(cx);
        self.refresh_active_view(cx);
        self.schedule_session(cx);
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn show_puzzle_screen(
        &mut self,
        link: &PuzzleLink,
        screen: PuzzleScreen,
        cx: &mut Context<Self>,
    ) {
        {
            let mut state = lock(&link.state);
            if state.closed {
                return;
            }
            state.screen = screen;
        }
        match screen {
            PuzzleScreen::Solve => link.reload_solve(cx),
            PuzzleScreen::Import => link.reload_import(cx),
        }
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn finish_puzzle_import(
        &mut self,
        link: &PuzzleLink,
        cx: &mut Context<Self>,
    ) {
        let (target, should_open) = {
            let state = lock(&link.state);
            if state.closed {
                return;
            }
            let snapshot = state.import.snapshot();
            let succeeded = matches!(snapshot.phase, ImportTabPhase::Succeeded(_));
            let should_open = succeeded
                && state.flow.database().is_none()
                && !state.flow.snapshot().loading_open;
            (snapshot.target.clone(), should_open)
        };
        if should_open && let Some(path) = target {
            let now = link.now();
            drop(self.apply_puzzle_action(link, PuzzleAction::OpenDatabase(path), now, cx));
        }
        self.show_puzzle_screen(link, PuzzleScreen::Solve, cx);
    }

    pub(super) fn open_puzzle_game(
        &mut self,
        link: &PuzzleLink,
        pgn: String,
        cx: &mut Context<Self>,
    ) {
        let parsed = kingfisher_domain::parse_pgn::parse_game(&pgn);
        let orientation = {
            let state = lock(&link.state);
            let solver = state
                .flow
                .snapshot()
                .board
                .as_ref()
                .map(|board| board.solver);
            if solver == Some(Color::Black) {
                Orientation::Black
            } else {
                Orientation::White
            }
        };
        let mut game = EditedGame::from_restored(parsed.tree, GameOrigin::New, true);
        game.set_orientation(orientation);
        if self
            .tabs
            .open_beside(link.tab_id, TabContent::game(game), true)
            .is_err()
        {
            return;
        }
        self.sync_tabs(cx);
        self.schedule_session(cx);
        self.refresh_active_view(cx);
        self.focus_active(cx);
        cx.notify();
    }
}

impl PuzzleLink {
    pub(super) fn on_solve_event(&self, event: SolvePuzzlesEvent, cx: &mut App) {
        let link = self.clone();
        drop(self.workspace.update(cx, |workspace, cx| match event {
            SolvePuzzlesEvent::ImportList => {
                workspace.show_puzzle_screen(&link, PuzzleScreen::Import, cx);
            }
            SolvePuzzlesEvent::ChooseDatabase => {
                workspace.choose_puzzle_database(&link, cx);
            }
            SolvePuzzlesEvent::OpenGame { pgn } => {
                workspace.open_puzzle_game(&link, pgn, cx);
            }
        }));
    }

    pub(super) fn on_import_event(&self, event: ImportPuzzlesEvent, cx: &mut App) {
        let link = self.clone();
        drop(self.workspace.update(cx, |workspace, cx| match event {
            ImportPuzzlesEvent::ChooseSource => {
                workspace.choose_import_source(&link, cx);
            }
            ImportPuzzlesEvent::ChooseTarget => {
                workspace.choose_import_target(&link, cx);
            }
            ImportPuzzlesEvent::SolvePuzzles => {
                workspace.finish_puzzle_import(&link, cx);
            }
        }));
    }
}
