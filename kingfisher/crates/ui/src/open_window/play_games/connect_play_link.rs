//! Shared play activity link helpers and background reply stream.

use futures_util::future::BoxFuture;
use gpui::{App, AsyncApp, Context, WeakEntity};
use kingfisher_app::play_engine::{PlayEventStream, PlaySessionId, PlaySnapshot};

use super::super::Workspace;
use super::arrange_play_tab::PlayBackground;
use super::{PlayActivity, PlayLink};

impl PlayLink {
    pub(super) fn snapshot(&self) -> Option<PlaySnapshot> {
        let state = self.state.borrow();
        state.tab.as_ref().map(|tab| tab.snapshot(self.now()))
    }

    pub(super) fn store_snapshot(&self, snapshot: Option<PlaySnapshot>) {
        *self.slot.borrow_mut() = snapshot;
    }

    pub(super) fn reload_view(&self, cx: &mut App) {
        let Some(weak) = self.view.borrow().clone() else {
            return;
        };
        if let Some(view) = weak.upgrade() {
            view.update(cx, |view, cx| view.reload(cx));
        }
    }

    pub(super) fn remember_closing(&self, future: BoxFuture<'static, ()>, cx: &mut App) {
        self.workspace
            .update(cx, |workspace, _| workspace.active.remember_closing(future))
            .unwrap_or(());
    }
}

impl PlayActivity {
    pub(super) fn finish_events(
        link: PlayLink,
        session: PlaySessionId,
        events: Box<dyn PlayEventStream>,
        cx: &mut Context<Workspace>,
    ) {
        cx.spawn(async move |_, cx| {
            pump_background(link, session, events, cx).await;
        })
        .detach();
    }
}

async fn pump_background(
    link: PlayLink,
    session: PlaySessionId,
    mut events: Box<dyn PlayEventStream>,
    cx: &mut AsyncApp,
) {
    let workspace = link.workspace.clone();
    while let Some(event) = events.next_event().await {
        let background = PlayBackground {
            link: link.clone(),
            session,
            event,
        };
        if !forward_background(&workspace, background, cx) {
            break;
        }
    }
}

fn forward_background(
    workspace: &WeakEntity<Workspace>,
    background: PlayBackground,
    cx: &mut AsyncApp,
) -> bool {
    workspace
        .update(cx, |workspace, cx| {
            workspace.apply_play_background(background, cx)
        })
        .unwrap_or(false)
}
