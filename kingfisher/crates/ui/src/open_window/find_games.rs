//! Connecting the find-games page to its flow, search jobs and timers.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, Task, WeakEntity};
use kingfisher_app::find_games::{
    FindGamesFlow, FindGamesRequest, FindGamesState, FindGamesTab, GameId, GameSort,
    ListPlayersRequest, ListTournamentsRequest, PositionMatch, SortDirection,
};
use kingfisher_app::run_jobs::Cancel;

mod open_game;
mod run_filter;
mod run_lists;
mod run_search;

use super::Workspace;
use super::start_workspace::defer_update;
use crate::find_games::{FindGamesAccess, FindGamesEvent, FindGamesView};

pub(super) struct FindGamesPage {
    pub(super) flow: Arc<FindGamesFlow>,
    pub(super) state: Option<Arc<FindGamesState>>,
    pub(super) slot: Rc<RefCell<Option<Arc<FindGamesState>>>>,
    pub(super) view: Entity<FindGamesView>,
    pub(super) games_cancel: Option<Cancel>,
    pub(super) players_cancel: Option<Cancel>,
    pub(super) tournaments_cancel: Option<Cancel>,
    pub(super) open_cancel: Option<Cancel>,
    pub(super) timer: Option<Task<()>>,
    /// Counts the opened databases. Each one numbers its searches from the
    /// start, so late results have to name the visit they belong to.
    visit: u64,
    /// The last job begun here. Its progress is shown below the games.
    pub(super) job: Option<FoundJob>,
}

/// What can be done with everything a search found and takes a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FoundJob {
    Export,
    Copy,
}

impl FindGamesPage {
    pub(super) fn new(
        port: Arc<dyn kingfisher_app::find_games::FindGamesPort>,
        weak: WeakEntity<Workspace>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let slot = Rc::new(RefCell::new(None));
        let read_slot = Rc::clone(&slot);
        let access = FindGamesAccess::new(move |_| read_slot.borrow().clone());
        let view = cx.new(|cx| {
            let mut view = FindGamesView::new(access, cx);
            view.set_event_handler(move |event, cx| defer_event(weak.clone(), event, cx));
            view
        });
        Self {
            flow: Arc::new(FindGamesFlow::new(port)),
            state: None,
            slot,
            view,
            games_cancel: None,
            players_cancel: None,
            tournaments_cancel: None,
            open_cancel: None,
            timer: None,
            visit: 0,
            job: None,
        }
    }
}

fn defer_event(weak: WeakEntity<Workspace>, event: FindGamesEvent, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.on_find_games_event(event, cx)
    });
}

impl Workspace {
    pub(super) fn publish_find_games(&mut self, cx: &mut Context<Self>) {
        *self.databases.find.slot.borrow_mut() = self.databases.find.state.clone();
        let view = self.databases.find.view.clone();
        view.update(cx, |view, cx| view.refresh(cx));
        cx.notify();
    }

    pub(super) fn open_find_games_database(&mut self, database: PathBuf, cx: &mut Context<Self>) {
        if self.is_open_in_find(&database) {
            self.publish_find_games(cx);
            return;
        }
        self.cancel_find_jobs();
        self.databases.find.visit = self.databases.find.visit.wrapping_add(1);
        self.databases.find.timer = None;
        self.hide_player(cx);
        let state = FindGamesState::new(database);
        let request = state.request().clone();
        self.databases.find.state = Some(Arc::new(state));
        self.publish_find_games(cx);
        self.start_find_search(request, cx);
    }

    /// Searches again with the same filter after games were added.
    pub(super) fn renew_find_games(&mut self, database: &Path, cx: &mut Context<Self>) {
        if self.is_open_in_find(database)
            && let Some(state) = self.find_state()
        {
            self.start_find_search(state.request().clone(), cx);
            self.renew_player(database, cx);
            if let Some(request) = self.player_request() {
                self.start_find_players(request, cx);
            }
            if let Some(request) = self.tournament_request() {
                self.start_find_tournaments(request, cx);
            }
        }
    }

    /// Drops the search of a database that is no longer there.
    pub(super) fn close_find_games(&mut self, database: &Path) {
        if self.is_open_in_find(database) {
            self.cancel_find_jobs();
            self.databases.find.timer = None;
            self.databases.find.state = None;
        }
    }

    fn is_open_in_find(&self, database: &Path) -> bool {
        let state = self.databases.find.state.as_ref();
        state.is_some_and(|state| state.database() == database)
    }

    pub(super) fn on_find_games_event(&mut self, event: FindGamesEvent, cx: &mut Context<Self>) {
        match event {
            FindGamesEvent::Back => self.show_database_catalogue(cx),
            FindGamesEvent::Tab(tab) => self.select_find_tab(tab, cx),
            FindGamesEvent::FilterEdited(request) => self.schedule_find_filter(request, cx),
            FindGamesEvent::Query(request) => self.query_find_games(request, cx),
            FindGamesEvent::Retry => self.retry_find_games(cx),
            FindGamesEvent::RetryPlayers => self.retry_find_players(cx),
            FindGamesEvent::RetryTournaments => self.retry_find_tournaments(cx),
            FindGamesEvent::UseBoardPosition(mode) => self.find_board_position(mode, cx),
            FindGamesEvent::LoadMore => self.load_more_find_games(cx),
            FindGamesEvent::Select(id) => self.select_find_game(id, cx),
            FindGamesEvent::OpenGame(id) => self.open_find_game(id, cx),
            FindGamesEvent::AskDelete(id) => self.ask_delete_game(id, cx),
            FindGamesEvent::CopyFound => self.ask_copy_found(cx),
            FindGamesEvent::ExportFound => self.export_found_games(cx),
            FindGamesEvent::AskDeleteFound => self.ask_delete_found(cx),
            FindGamesEvent::Sort(sort, direction) => self.sort_find_games(sort, direction, cx),
            FindGamesEvent::PlayerSearch(text) => self.search_find_players(text, cx),
            FindGamesEvent::TournamentSearch(text) => self.search_find_tournaments(text, cx),
            FindGamesEvent::SortPlayers(sort, direction) => {
                self.sort_find_players(sort, direction, cx)
            }
            FindGamesEvent::SortTournaments(sort, direction) => {
                self.sort_find_tournaments(sort, direction, cx)
            }
            FindGamesEvent::LoadMorePlayers => self.load_more_find_players(cx),
            FindGamesEvent::LoadMoreTournaments => self.load_more_find_tournaments(cx),
            FindGamesEvent::SelectPlayer(name) => self.select_find_player(&name, cx),
            FindGamesEvent::SelectTournament(name) => self.select_find_tournament(&name, cx),
            FindGamesEvent::FilterByPlayer(name) => self.filter_find_by_player(name, cx),
            FindGamesEvent::FilterByTournament(name) => self.filter_find_by_tournament(name, cx),
            FindGamesEvent::Cancel => self.cancel_find_jobs(),
            FindGamesEvent::DismissError => self.dismiss_find_error(cx),
        }
    }

    pub(super) fn find_state(&self) -> Option<FindGamesState> {
        self.databases.find.state.as_deref().cloned()
    }

    pub(super) fn replace_find_state(&mut self, state: FindGamesState, cx: &mut Context<Self>) {
        self.databases.find.state = Some(Arc::new(state));
        self.publish_find_games(cx);
    }

    fn select_find_tab(&mut self, tab: FindGamesTab, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        state.set_tab(tab);
        self.replace_find_state(state, cx);
        match tab {
            FindGamesTab::Players if self.player_request().is_none() => {
                let database = self.database_of_find();
                self.start_find_players(ListPlayersRequest::new(database), cx);
            }
            FindGamesTab::Tournaments if self.tournament_request().is_none() => {
                let database = self.database_of_find();
                self.start_find_tournaments(ListTournamentsRequest::new(database), cx);
            }
            _ => {}
        }
    }

    fn database_of_find(&self) -> PathBuf {
        self.databases
            .find
            .state
            .as_ref()
            .map_or_else(PathBuf::new, |state| state.database().to_path_buf())
    }

    fn player_request(&self) -> Option<ListPlayersRequest> {
        self.databases
            .find
            .state
            .as_ref()
            .and_then(|state| state.player_request().cloned())
    }

    fn tournament_request(&self) -> Option<ListTournamentsRequest> {
        self.databases
            .find
            .state
            .as_ref()
            .and_then(|state| state.tournament_request().cloned())
    }

    fn schedule_find_filter(&mut self, request: FindGamesRequest, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let now = cx.background_executor().now();
        state.schedule_filter(request, now);
        self.replace_find_state(state, cx);
        self.arm_find_debounce(cx);
    }

    fn query_find_games(&mut self, request: FindGamesRequest, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let request = state.submit_filter(request);
        self.replace_find_state(state, cx);
        self.start_find_search(request, cx);
    }

    fn retry_find_games(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.find_state() else {
            return;
        };
        self.query_find_games(state.request().clone(), cx);
    }

    fn retry_find_players(&mut self, cx: &mut Context<Self>) {
        let request = self
            .player_request()
            .unwrap_or_else(|| ListPlayersRequest::new(self.database_of_find()));
        self.start_find_players(request, cx);
    }

    fn retry_find_tournaments(&mut self, cx: &mut Context<Self>) {
        let request = self
            .tournament_request()
            .unwrap_or_else(|| ListTournamentsRequest::new(self.database_of_find()));
        self.start_find_tournaments(request, cx);
    }

    fn sort_find_games(
        &mut self,
        sort: GameSort,
        direction: SortDirection,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.find_state() else {
            return;
        };
        let mut request = state.request().clone();
        request.order.sort = sort;
        request.order.direction = direction;
        request.after = None;
        self.query_find_games(request, cx);
    }

    fn select_find_game(&mut self, id: GameId, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        if state.select_game(id) {
            self.replace_find_state(state, cx);
        }
    }

    fn dismiss_find_error(&mut self, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        state.dismiss_error();
        state.dismiss_list_error();
        self.replace_find_state(state, cx);
    }

    pub(super) fn cancel_find_jobs(&mut self) {
        for slot in [
            &mut self.databases.find.games_cancel,
            &mut self.databases.find.players_cancel,
            &mut self.databases.find.tournaments_cancel,
        ] {
            if let Some(cancel) = slot.take() {
                cancel.cancel();
            }
        }
    }

    fn find_board_position(&mut self, mode: PositionMatch, cx: &mut Context<Self>) {
        let Some(position) = self
            .tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.position().clone())
        else {
            return;
        };
        let Some(state) = self.find_state() else {
            return;
        };
        let mut request = state.request().clone();
        request.condition = Some(mode.condition(&position));
        request.after = None;
        self.query_find_games(request, cx);
    }
}
