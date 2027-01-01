//! Connecting the profile of a player to the list of players.

use std::path::Path;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::summarize_player::{PlayerState, SummarizePlayerError, SummarizePlayerPort};

use super::Workspace;
use super::find_fide_player::FideLookup;
use super::start_workspace::defer_update;
use crate::summarize_player::{SummarizePlayerEvent, SummarizePlayerView};

/// The profile next to the list of players.
pub(super) struct PlayerProfile {
    pub(super) view: Entity<SummarizePlayerView>,
    port: Arc<dyn SummarizePlayerPort>,
    state: Option<PlayerState>,
    reading: Cancel,
    /// What FIDE knows about the same player.
    pub(super) fide: FideLookup,
}

impl PlayerProfile {
    /// Name of the shown player.
    pub(super) fn name(&self) -> Option<&str> {
        self.state.as_ref().map(PlayerState::name)
    }

    pub(super) fn new(
        port: Arc<dyn SummarizePlayerPort>,
        weak: WeakEntity<Workspace>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let fide = FideLookup::new(weak.clone(), cx);
        let decide = move |event, cx: &mut App| {
            defer_update(cx, weak.clone(), move |workspace, cx| {
                workspace.on_player_event(event, cx);
            });
        };
        let view = cx.new(|cx| {
            let mut view = SummarizePlayerView::new(decide);
            view.set_rating_list(fide.view(), cx);
            view
        });
        Self {
            view,
            port,
            state: None,
            reading: Cancel::new(),
            fide,
        }
    }

    pub(super) fn is_shown(&self) -> bool {
        self.state.is_some()
    }

    /// The player shown from `database`.
    pub(super) fn name_in(&self, database: &Path) -> Option<&str> {
        let state = self.state.as_ref();
        let state = state.filter(|state| state.database() == database);
        state.map(PlayerState::name)
    }
}

impl Workspace {
    fn on_player_event(&mut self, event: SummarizePlayerEvent, cx: &mut Context<Self>) {
        match event {
            SummarizePlayerEvent::ShowGames(name) => self.filter_find_by_player(name, cx),
            SummarizePlayerEvent::Close => self.hide_player(cx),
            SummarizePlayerEvent::ChooseSpeed(speed) => {
                if let Some(state) = &mut self.databases.player.state {
                    state.choose_speed(speed);
                }
                self.publish_player(cx);
            }
        }
    }

    fn publish_player(&mut self, cx: &mut Context<Self>) {
        let state = self.databases.player.state.clone();
        let view = &self.databases.player.view;
        view.update(cx, |view, cx| view.set_state(state, cx));
        cx.notify();
    }

    /// Shows the profile of `name`, unless it is already there.
    pub(super) fn show_player(&mut self, database: &Path, name: &str, cx: &mut Context<Self>) {
        if self.databases.player.name_in(database) != Some(name) {
            self.databases.player.fide.forget(cx);
            self.read_player(
                PlayerState::new(database.to_path_buf(), name.to_owned()),
                cx,
            );
        }
    }

    /// Reads the shown profile again after the games of `database` changed.
    pub(super) fn renew_player(&mut self, database: &Path, cx: &mut Context<Self>) {
        let state = self.databases.player.state.as_ref();
        if let Some(state) = state.filter(|state| state.database() == database) {
            self.read_player(state.clone(), cx);
        }
    }

    pub(super) fn hide_player(&mut self, cx: &mut Context<Self>) {
        self.databases.player.reading.cancel();
        self.databases.player.state = None;
        self.databases.player.fide.forget(cx);
        self.publish_player(cx);
    }

    fn read_player(&mut self, state: PlayerState, cx: &mut Context<Self>) {
        let (database, name) = (state.database().to_path_buf(), state.name().to_owned());
        self.databases.player.reading.cancel();
        let cancel = Cancel::new();
        self.databases.player.reading = cancel.clone();
        let replaced = cancel.clone();
        self.databases.player.state = Some(state);
        self.publish_player(cx);
        let port = Arc::clone(&self.databases.player.port);
        self.spawn_job(
            cx,
            move || port.list_games(&database, &name, &cancel),
            move |workspace, result, cx| {
                let lost = SummarizePlayerError::Failed("the reading ended early".to_owned());
                let games = workspace.finished_job(result, lost, cx);
                // By now another player may be shown.
                if replaced.is_cancelled() {
                    return;
                }
                if let Some(state) = &mut workspace.databases.player.state {
                    state.finish(games);
                }
                workspace.publish_player(cx);
            },
        );
    }
}
