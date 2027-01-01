//! Looking the shown player up in the rating list of FIDE.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyView, App, AppContext as _, Context, Entity, Task, WeakEntity};
use kingfisher_app::find_fide_player::FideState;
use kingfisher_app::run_jobs::Cancel;

use super::Workspace;
use super::request_online::wait_for;
use super::start_workspace::defer_update;
use crate::find_fide_player::{FindFidePlayerEvent, FindFidePlayerView};

/// The question about one player; it ends with the profile of that player.
pub(super) struct FideLookup {
    view: Entity<FindFidePlayerView>,
    asking: Task<()>,
}

impl FideLookup {
    pub(super) fn new(weak: WeakEntity<Workspace>, cx: &mut Context<Workspace>) -> Self {
        let decide = move |event, cx: &mut App| {
            defer_update(cx, weak.clone(), move |workspace, cx| match event {
                FindFidePlayerEvent::Find => workspace.find_at_fide(cx),
                FindFidePlayerEvent::OpenPage(page) => cx.open_url(&page),
            });
        };
        Self {
            view: cx.new(|_| FindFidePlayerView::new(decide)),
            asking: Task::ready(()),
        }
    }

    pub(super) fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    /// Drops the question and its answer, as another player is shown.
    pub(super) fn forget(&mut self, cx: &mut Context<Workspace>) {
        self.asking = Task::ready(());
        self.show(FideState::NotAsked, cx);
    }

    fn show(&self, state: FideState, cx: &mut Context<Workspace>) {
        self.view.update(cx, |view, cx| view.set_state(state, cx));
    }
}

impl Workspace {
    /// Only asked when the user wants it, as the name goes to a server.
    fn find_at_fide(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.databases.player.name().map(ToOwned::to_owned) else {
            return;
        };
        let list = Arc::clone(&self.services.online.fide);
        let answer = async move { list.find(&name, &Cancel::new()).await };
        let take = |workspace: &mut Self, answer, cx: &mut Context<Self>| {
            let state = FideState::from_answer(answer);
            workspace.databases.player.fide.show(state, cx);
        };
        let asking = wait_for(Duration::ZERO, answer, take, cx);
        let fide = &mut self.databases.player.fide;
        fide.asking = asking;
        fide.show(FideState::Asking, cx);
    }
}
