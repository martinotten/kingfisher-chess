//! Player and tournament list jobs of the find-games page.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::filter_games::PlayerFilter;
use kingfisher_app::find_games::{
    FindGamesError, FindGamesTab, PlayerSort, SortDirection, TournamentSort,
};
use kingfisher_app::run_jobs::Cancel;

use super::super::{JobFailure, Workspace};

impl Workspace {
    pub(super) fn start_find_players(
        &mut self,
        request: kingfisher_app::find_games::ListPlayersRequest,
        cx: &mut Context<Self>,
    ) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let (generation, request) = state.begin_players(request);
        self.replace_find_state(state, cx);
        self.spawn_find_players(generation, request, cx);
    }

    fn spawn_find_players(
        &mut self,
        generation: u64,
        request: kingfisher_app::find_games::ListPlayersRequest,
        cx: &mut Context<Self>,
    ) {
        if let Some(cancel) = self.databases.find.players_cancel.take() {
            cancel.cancel();
        }
        let cancel = Cancel::new();
        self.databases.find.players_cancel = Some(cancel.clone());
        let visit = self.databases.find.visit;
        let flow = Arc::clone(&self.databases.find.flow);
        self.spawn_job(
            cx,
            move || flow.list_players(&request, &cancel),
            move |workspace, result, cx| {
                if workspace.databases.find.visit == visit {
                    workspace.apply_find_players(generation, result, cx);
                }
            },
        );
    }

    fn apply_find_players(
        &mut self,
        generation: u64,
        result: Result<Result<kingfisher_app::find_games::PlayerPage, FindGamesError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        let result = self.finished_job(result, FindGamesError::Cancelled, cx);
        let Some(mut state) = self.find_state() else {
            return;
        };
        if state.apply_players_page(generation, result) {
            // The profile may be there before the list of its player.
            if let Some(name) = self.databases.player.name_in(state.database()) {
                state.select_player(name);
            }
            self.replace_find_state(state, cx);
        }
    }

    pub(super) fn start_find_tournaments(
        &mut self,
        request: kingfisher_app::find_games::ListTournamentsRequest,
        cx: &mut Context<Self>,
    ) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let (generation, request) = state.begin_tournaments(request);
        self.replace_find_state(state, cx);
        self.spawn_find_tournaments(generation, request, cx);
    }

    fn spawn_find_tournaments(
        &mut self,
        generation: u64,
        request: kingfisher_app::find_games::ListTournamentsRequest,
        cx: &mut Context<Self>,
    ) {
        if let Some(cancel) = self.databases.find.tournaments_cancel.take() {
            cancel.cancel();
        }
        let cancel = Cancel::new();
        self.databases.find.tournaments_cancel = Some(cancel.clone());
        let visit = self.databases.find.visit;
        let flow = Arc::clone(&self.databases.find.flow);
        self.spawn_job(
            cx,
            move || flow.list_tournaments(&request, &cancel),
            move |workspace, result, cx| {
                if workspace.databases.find.visit == visit {
                    workspace.apply_find_tournaments(generation, result, cx);
                }
            },
        );
    }

    fn apply_find_tournaments(
        &mut self,
        generation: u64,
        result: Result<
            Result<kingfisher_app::find_games::TournamentPage, FindGamesError>,
            JobFailure,
        >,
        cx: &mut Context<Self>,
    ) {
        let result = self.finished_job(result, FindGamesError::Cancelled, cx);
        let Some(mut state) = self.find_state() else {
            return;
        };
        if state.apply_tournaments_page(generation, result) {
            self.replace_find_state(state, cx);
        }
    }

    pub(super) fn load_more_find_players(&mut self, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let Some((generation, request)) = state.begin_next_players_page() else {
            return;
        };
        self.replace_find_state(state, cx);
        self.spawn_find_players(generation, request, cx);
    }

    pub(super) fn load_more_find_tournaments(&mut self, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let Some((generation, request)) = state.begin_next_tournaments_page() else {
            return;
        };
        self.replace_find_state(state, cx);
        self.spawn_find_tournaments(generation, request, cx);
    }

    pub(super) fn search_find_players(&mut self, text: String, cx: &mut Context<Self>) {
        let mut request = self.player_request().unwrap_or_else(|| {
            kingfisher_app::find_games::ListPlayersRequest::new(self.database_of_find())
        });
        request.text = (!text.is_empty()).then_some(text);
        request.after = None;
        let Some(mut state) = self.find_state() else {
            return;
        };
        let now = cx.background_executor().now();
        state.schedule_players_search(request, now);
        self.replace_find_state(state, cx);
        self.arm_find_debounce(cx);
    }

    pub(super) fn search_find_tournaments(&mut self, text: String, cx: &mut Context<Self>) {
        let mut request = self.tournament_request().unwrap_or_else(|| {
            kingfisher_app::find_games::ListTournamentsRequest::new(self.database_of_find())
        });
        request.text = (!text.is_empty()).then_some(text);
        request.after = None;
        let Some(mut state) = self.find_state() else {
            return;
        };
        let now = cx.background_executor().now();
        state.schedule_tournaments_search(request, now);
        self.replace_find_state(state, cx);
        self.arm_find_debounce(cx);
    }

    pub(super) fn sort_find_players(
        &mut self,
        sort: PlayerSort,
        direction: SortDirection,
        cx: &mut Context<Self>,
    ) {
        let mut request = self.player_request().unwrap_or_else(|| {
            kingfisher_app::find_games::ListPlayersRequest::new(self.database_of_find())
        });
        request.sort = sort;
        request.direction = direction;
        request.after = None;
        self.start_find_players(request, cx);
    }

    pub(super) fn sort_find_tournaments(
        &mut self,
        sort: TournamentSort,
        direction: SortDirection,
        cx: &mut Context<Self>,
    ) {
        let mut request = self.tournament_request().unwrap_or_else(|| {
            kingfisher_app::find_games::ListTournamentsRequest::new(self.database_of_find())
        });
        request.sort = sort;
        request.direction = direction;
        request.after = None;
        self.start_find_tournaments(request, cx);
    }

    pub(super) fn select_find_player(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        state.select_player(name);
        let database = state.database().to_path_buf();
        self.replace_find_state(state, cx);
        self.show_player(&database, name, cx);
    }

    /// Shows the profile of `name` next to the players of the open database.
    pub(in crate::open_window) fn describe_find_player(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        self.select_find_tab(FindGamesTab::Players, cx);
        self.select_find_player(name, cx);
    }

    pub(super) fn select_find_tournament(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        state.select_tournament(name);
        self.replace_find_state(state, cx);
    }

    pub(in crate::open_window) fn filter_find_by_player(
        &mut self,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter.players = vec![PlayerFilter {
            name: Some(name),
            ..PlayerFilter::default()
        }];
        request.after = None;
        state.set_tab(FindGamesTab::Games);
        let request = state.submit_filter(request);
        self.replace_find_state(state, cx);
        self.start_find_search(request, cx);
    }

    pub(super) fn filter_find_by_tournament(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(mut state) = self.find_state() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter.event = Some(name);
        request.after = None;
        state.set_tab(FindGamesTab::Games);
        let request = state.submit_filter(request);
        self.replace_find_state(state, cx);
        self.start_find_search(request, cx);
    }
}
