//! Tabs, active views and editor updates inside the workspace.

use gpui::{App, Context, FocusHandle, Focusable};
use kingfisher_app::analyse_position::PositionPath;
use kingfisher_app::arrange_tabs::{Page, TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin, PlayChoice};
use kingfisher_app::locate_game::OpenedGame;
use kingfisher_app::open_game::Neighbour;
use kingfisher_app::play_sound::SoundChoice;
use kingfisher_app::restore_session::{apply_activation, apply_check, take_activation, take_check};
use shakmaty::{EnPassantMode, Move, fen::Fen};

use super::describe_tab::{ActiveKind, active_kind};
use super::navigate_window::position_path_of;
use super::report_problems::issue_problem;
use super::report_problems::job_failure_problem;
use super::{JobFailure, Workspace};
use crate::edit_game::{EditGameEvent, GameSnapshot};
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn new_game(&mut self, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            ws.tabs.open(TabContent::game(EditedGame::new()));
            ws.after_tabs_changed(cx);
            ws.refresh_active_view(cx);
            ws.focus_active(cx);
        });
    }

    /// A new game that begins with a move made on the start page.
    pub(super) fn begin_game_with(&mut self, played: Move, cx: &mut Context<Self>) {
        let mut game = EditedGame::new();
        if game.play_move(played, PlayChoice::NewVariation).is_ok() {
            self.open_game_tab(game, cx);
        }
    }

    pub(super) fn new_tab(&mut self, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            ws.tabs.open(TabContent::Start);
            ws.after_tabs_changed(cx);
            ws.refresh_active_view(cx);
            ws.focus_active(cx);
        });
    }

    pub(super) fn activate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            if ws.tabs.active() == Some(id) {
                ws.focus_active(cx);
                return;
            }
            if ws.tabs.activate(id).is_ok() {
                ws.reveal_active_tab(cx);
            }
        });
    }

    pub(super) fn reveal_active_tab(&mut self, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        self.refresh_active_view(cx);
        self.schedule_session(cx);
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn after_tabs_changed(&mut self, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        self.schedule_session(cx);
        cx.notify();
    }

    pub(super) fn refresh_active_view(&mut self, cx: &mut Context<Self>) {
        let active = self.tabs.active();
        let same = self
            .active
            .view
            .as_ref()
            .is_some_and(|(id, _)| Some(*id) == active);
        if !same {
            self.clear_panel_analysis();
        }
        match active_kind(&self.tabs) {
            ActiveKind::Start => self.sync_start_page(cx),
            ActiveKind::Game(id) => self.ensure_game_content(id, cx),
            ActiveKind::Pending(id) => self.request_activation(id, cx),
            ActiveKind::Activity(id) => {
                self.ensure_activity(id, cx);
            }
            ActiveKind::Missing => {
                self.stop_current_analysis();
            }
        }
        self.sync_activity_visibility(cx);
        self.refresh_explorer(cx);
        cx.notify();
    }

    fn sync_activity_visibility(&mut self, cx: &mut Context<Self>) {
        let visible = (self.pages.page() == super::Page::Board)
            .then_some(self.tabs.active())
            .flatten();
        for (id, activity) in &mut self.activities {
            if Some(*id) == visible {
                activity.shown(cx);
            } else {
                activity.hidden(cx);
            }
        }
    }

    pub(super) fn hide_activities(&mut self, cx: &mut Context<Self>) {
        for activity in self.activities.values_mut() {
            activity.hidden(cx);
        }
    }

    fn ensure_game_content(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.active.view.is_none() {
            self.create_game_view(id, cx);
        }
        if self.active.analysis.is_none()
            && self.pages.page() == super::Page::Board
            && !self.setups.contains_key(&id)
        {
            self.start_active_analysis(id, cx);
        }
    }

    pub(super) fn apply_game_update(
        &mut self,
        tab_id: TabId,
        change: &mut dyn FnMut(&mut EditedGame),
        cx: &mut Context<Self>,
    ) -> Option<GameSnapshot> {
        let (snapshot, content_changed, is_file) = {
            let tab = self.tabs.tab_mut(tab_id)?;
            let game = tab.content_mut().as_game_mut()?;
            let before = game.revision();
            change(game);
            let changed = game.revision() != before;
            let file = matches!(game.origin(), GameOrigin::File(_));
            (GameSnapshot::capture(game), changed, file)
        };
        if self
            .active
            .view
            .as_ref()
            .is_some_and(|(id, _)| *id == tab_id)
            && let Some(slot) = &self.active.slot
        {
            *slot.borrow_mut() = Some(snapshot.clone());
        }
        self.publish_review(tab_id, cx);
        self.sync_tabs(cx);
        self.schedule_session(cx);
        if content_changed && is_file {
            self.schedule_auto_save(tab_id, cx);
        }
        Some(snapshot)
    }

    pub(super) fn on_edit_event(
        &mut self,
        tab_id: TabId,
        event: EditGameEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditGameEvent::PositionChanged => self.on_position_changed(tab_id, cx),
            EditGameEvent::PanelChanged(panel) => {
                self.panels.insert(tab_id, panel);
                self.on_game_panel_changed(tab_id, panel, cx);
            }
            EditGameEvent::ContentChanged => {
                if self.tabs.active() == Some(tab_id) {
                    self.refresh_analysis_at_active(cx);
                }
            }
            EditGameEvent::MovePlayed { san } => self.play_sound(SoundChoice::for_move(&san)),
            EditGameEvent::SaveImage { svg } => self.save_board_image(svg, cx),
            EditGameEvent::ReviewGame => self.start_review(tab_id, cx),
            EditGameEvent::ToggleEvaluation => self.toggle_evaluation(cx),
            EditGameEvent::ToggleEngines => self.toggle_engines(tab_id, cx),
            EditGameEvent::ToggleMoves => self.toggle_moves(cx),
            EditGameEvent::PreviousGame => self.open_neighbour(tab_id, Neighbour::Previous, cx),
            EditGameEvent::NextGame => self.open_neighbour(tab_id, Neighbour::Next, cx),
            EditGameEvent::PlayFromHere => self.play_from_game(tab_id, cx),
            EditGameEvent::SetUpPosition => self.set_up_in_game(tab_id, cx),
        }
    }

    fn toggle_moves(&mut self, cx: &mut Context<Self>) {
        self.moves_hidden = !self.moves_hidden;
        let hidden = self.moves_hidden;
        if let Some((_, view)) = &self.active.view {
            view.update(cx, |view, cx| view.hide_moves(hidden, cx));
        }
    }

    fn play_from_game(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            return;
        };
        let fen = Fen::from_position(game.position(), EnPassantMode::Legal).to_string();
        self.play_from_here(fen, cx);
    }

    pub(super) fn active_position_path(&self) -> Option<PositionPath> {
        let id = self.tabs.active()?;
        let game = self.tabs.tab(id)?.content().as_game()?;
        position_path_of(game)
    }

    pub(super) fn active_game_present(&self) -> bool {
        self.tabs
            .active_tab()
            .is_some_and(|tab| tab.content().as_game().is_some())
    }

    pub(super) fn reload_active_game_view(&mut self, cx: &mut Context<Self>) {
        if let Some((id, view)) = self.active.view.clone()
            && self.tabs.active() == Some(id)
        {
            cx.defer(move |cx| {
                view.update(cx, |view, cx| view.reload(cx));
            });
        }
    }

    /// Where the keyboard goes on the shown page; the tabs decide for themselves.
    fn page_focus(&self, cx: &App) -> Option<FocusHandle> {
        match self.pages.page() {
            Page::Board => None,
            Page::Files => Some(self.browse_view.read(cx).focus_handle(cx)),
            Page::Databases => Some(self.databases.focus(cx)),
            Page::Accounts => Some(self.accounts.view.read(cx).focus_handle(cx)),
            Page::Engines => Some(self.install_view.read(cx).focus_handle(cx)),
            Page::Settings => Some(self.settings.view.read(cx).focus_handle(cx)),
        }
    }

    pub(super) fn focus_active(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.window_handle else {
            return;
        };
        let focus = if self.decision_dialog.read(cx).is_visible() {
            self.decision_dialog.read(cx).focus_handle(cx)
        } else if let Some(overlay) = &self.overlay {
            overlay.focus_handle(cx)
        } else if let Some(page) = self.page_focus(cx) {
            page
        } else if let Some(setup) = self.active_setup() {
            setup.read(cx).focus_handle(cx)
        } else if let Some(activity) = self.tabs.active().and_then(|id| self.activities.get(&id)) {
            activity.focus_handle(cx)
        } else if let Some((_, view)) = &self.active.view {
            view.read(cx).focus_handle(cx)
        } else {
            self.focus_handle.clone()
        };
        cx.defer(move |cx| {
            drop(handle.update(cx, |_, window, cx| window.focus(&focus, cx)));
        });
    }

    pub(super) fn show_loaded_game(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        if self.tabs.active() == Some(tab_id) {
            self.refresh_active_view(cx);
            self.focus_active(cx);
        }
        self.schedule_session(cx);
        cx.notify();
    }

    /// Opens a game that has no file in its own tab and shows it.
    pub(super) fn open_game_tab(&mut self, game: EditedGame, cx: &mut Context<Self>) {
        let id = self.tabs.open_new(TabContent::game(game));
        self.show_tabs(cx);
        self.show_loaded_game(id, cx);
    }

    pub(super) fn open_loaded_game(&mut self, opened: OpenedGame, cx: &mut Context<Self>) -> TabId {
        let id = self
            .tabs
            .open(TabContent::game(EditedGame::from_opened(opened)));
        self.show_tabs(cx);
        self.show_loaded_game(id, cx);
        self.start_check_tab(id, cx);
        id
    }

    fn request_activation(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.activating.contains(&tab_id) {
            return;
        }
        if let Ok(Some(request)) = take_activation(&mut self.tabs, tab_id) {
            self.activating.insert(tab_id);
            self.spawn_job(
                cx,
                move || request.run(),
                move |workspace, result, cx| match result {
                    Ok(activated) => workspace.activation_finished(tab_id, activated, cx),
                    Err(failure) => workspace.activation_job_failed(tab_id, failure, cx),
                },
            );
        }
        cx.notify();
    }

    fn activation_job_failed(
        &mut self,
        tab_id: TabId,
        failure: JobFailure,
        cx: &mut Context<Self>,
    ) {
        self.activating.remove(&tab_id);
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        cx.notify();
    }

    fn activation_finished(
        &mut self,
        tab_id: TabId,
        activated: kingfisher_app::restore_session::ActivatedTab,
        cx: &mut Context<Self>,
    ) {
        self.activating.remove(&activated.tab_id());
        if !matches!(apply_activation(&mut self.tabs, activated), Ok(true)) {
            return;
        }
        self.sync_tabs(cx);
        if self.tabs.active() != Some(tab_id) {
            return;
        }
        self.refresh_active_view(cx);
        self.focus_active(cx);
        if self.tab_issue(tab_id).is_none() {
            self.start_check_tab(tab_id, cx);
        }
        self.schedule_session(cx);
    }

    pub(super) fn start_check_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Ok(Some(check)) = take_check(&self.tabs, tab_id) else {
            return;
        };
        let port = std::sync::Arc::clone(&self.services.game.session_port);
        self.spawn_job(
            cx,
            move || check.run(port.as_ref()),
            |workspace, result, cx| match result {
                Ok(checked) => workspace.check_finished(checked, cx),
                Err(failure) => workspace.check_job_failed(failure, cx),
            },
        );
    }

    fn check_job_failed(&mut self, failure: JobFailure, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.schedule_session(cx);
        cx.notify();
    }

    fn check_finished(
        &mut self,
        checked: kingfisher_app::restore_session::CheckedTab,
        cx: &mut Context<Self>,
    ) {
        let issue = checked.issue().cloned();
        if !matches!(apply_check(&mut self.tabs, checked), Ok(true)) {
            return;
        }
        if let Some(issue) = issue {
            let language = Language::current(cx);
            self.emit_problem(issue_problem(language, &issue), cx);
        }
        self.schedule_session(cx);
        cx.notify();
    }
}
