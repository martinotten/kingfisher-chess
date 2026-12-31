//! Asking Lichess about the position on the board and opening the games it lists.

use std::sync::Arc;
use std::time::Duration;

use gpui::Context;
use kingfisher_app::arrange_tabs::{Page, TabId};
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::explore_online::{
    ExplorerError, ExplorerToken, OnlinePosition, OnlineQuery, OnlineSettings, OnlineSource,
    SETTINGS_KEY,
};
use kingfisher_app::remember_choice::ChoiceStore;
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::GameTree;

use super::Workspace;
use super::request_online::{ASK_DELAY, Question, wait_for};
use crate::explore_online::{ExploreOnlineEvent, explorer_problem};
use crate::translate_text::Language;

/// The settings of the online explorer and its current question.
pub(super) struct OnlineExplorer {
    pub(super) settings: OnlineSettings,
    pub(super) question: Question<OnlineQuery, OnlinePosition, ExplorerError>,
    opening: Cancel,
}

impl OnlineExplorer {
    pub(super) fn load(choices: &dyn ChoiceStore) -> Self {
        Self {
            settings: OnlineSettings::load(choices).0,
            question: Question::new(),
            opening: Cancel::new(),
        }
    }
}

impl Workspace {
    /// Explores other games; `None` explores the database on this computer.
    pub(super) fn choose_online_source(
        &mut self,
        source: Option<OnlineSource>,
        cx: &mut Context<Self>,
    ) {
        self.change_online_settings(|settings| settings.source = source, cx);
    }

    fn change_online_settings(
        &mut self,
        change: impl FnOnce(&mut OnlineSettings),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.explorer.online.settings);
        let settings = self.explorer.online.settings.clone();
        self.save_setting_in_order(SETTINGS_KEY, move |store| settings.save(store), cx);
        self.refresh_explorer(cx);
        self.publish_online(cx);
    }

    fn online_query(&self) -> Option<OnlineQuery> {
        Some(OnlineQuery {
            source: self.explorer.online.settings.source?,
            position: self.explorer_position()?,
            filter: self.explorer.online.settings.filter.clone(),
        })
    }

    pub(super) fn refresh_online(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.online_query() else {
            self.explorer.online.question.stop();
            return;
        };
        if !self.explorer.online.question.is_open(&query) {
            return;
        }
        let explorer = Arc::clone(&self.services.online.explorer);
        let (number, cancel) = self.explorer.online.question.begin(query.clone());
        if let Some(known) = explorer.known(&query, self.services.now()) {
            self.explorer.online.question.finish(number, Ok(known));
        } else {
            let asked = query.clone();
            let token = self.accounts.state.lichess_token();
            let token = token.map(|token| ExplorerToken::new(token.secret()));
            let answer = async move { explorer.explore(&asked, token, &cancel).await };
            let take = move |workspace: &mut Self, result, cx: &mut Context<Self>| {
                workspace.remember_online(&query, &result);
                workspace.finish_online(number, result, cx);
            };
            let asking = wait_for(ASK_DELAY, answer, take, cx);
            self.explorer.online.question.wait_with(asking);
        }
        self.publish_online(cx);
    }

    fn finish_online(
        &mut self,
        number: u64,
        result: Result<OnlinePosition, ExplorerError>,
        cx: &mut Context<Self>,
    ) {
        if matches!(&result, Err(error) if error.needs_sign_in()) {
            self.accounts.state.reject_lichess_token();
            self.accounts_changed(cx);
        }
        if self.explorer.online.question.finish(number, result) {
            self.publish_online(cx);
        }
    }

    fn remember_online(&self, query: &OnlineQuery, result: &Result<OnlinePosition, ExplorerError>) {
        if let Ok(answer) = result {
            let now = self.services.now();
            self.services.online.explorer.remember(query, answer, now);
        }
    }

    pub(super) fn publish_online(&mut self, cx: &mut Context<Self>) {
        let source = self.explorer.online.settings.source;
        let state = self.explorer.online.question.state();
        self.update_explorer_panel(cx, |panel, cx| panel.show_online(source, state, cx));
    }

    pub(super) fn on_online_event(
        &mut self,
        tab_id: TabId,
        event: ExploreOnlineEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ExploreOnlineEvent::PlayMove(mv) => self.play_explorer_move(tab_id, mv, cx),
            ExploreOnlineEvent::OpenGame { source, id } => self.open_online_game(source, id, cx),
            ExploreOnlineEvent::ChangeFilter(filter) => {
                self.change_online_settings(|settings| settings.filter = filter, cx);
            }
            ExploreOnlineEvent::SignIn => self.show_page(Page::Accounts, cx),
            ExploreOnlineEvent::Retry => {
                self.explorer.online.question.stop();
                self.refresh_online(cx);
            }
        }
    }

    /// Fetches a listed game; choosing another one before it arrives replaces it.
    fn open_online_game(&mut self, source: OnlineSource, id: String, cx: &mut Context<Self>) {
        self.explorer.online.opening.cancel();
        let cancel = Cancel::new();
        self.explorer.online.opening = cancel.clone();
        let explorer = Arc::clone(&self.services.online.explorer);
        let answer = async move {
            let result = explorer.game(source, &id, &cancel).await;
            (!cancel.is_cancelled()).then_some(result)
        };
        let take = |workspace: &mut Self, result, cx: &mut Context<Self>| {
            if let Some(result) = result {
                workspace.finish_online_game(result, cx);
            }
        };
        wait_for(Duration::ZERO, answer, take, cx).detach();
    }

    fn finish_online_game(
        &mut self,
        result: Result<GameTree, ExplorerError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(tree) => self.run_route(cx, |workspace, cx| {
                workspace.open_game_tab(EditedGame::from_tree(tree), cx);
            }),
            Err(error) => {
                let problem = explorer_problem(Language::current(cx), &error);
                self.emit_problem(problem, cx);
            }
        }
    }
}
