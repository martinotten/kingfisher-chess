//! Applying play actions, running their effects and starting games.

use gpui::App;
use kingfisher_app::edit_game::Orientation;
use kingfisher_app::play_engine::{
    PlayAction, PlayEffects, PlayError, PlaySnapshot, PlayStart, Timestamp,
};

use super::super::PlayRequest;
use super::PlayLink;
use super::arrange_play_tab::{PlayCompletion, PlayHandOver};
use super::orientation_of;

pub(super) fn apply(
    link: &PlayLink,
    action: &PlayAction,
    cx: &mut App,
) -> Result<Option<PlaySnapshot>, PlayError> {
    let now = link.now();
    let date = link.date();
    let (effects, snapshot, orientation) = {
        let mut state = link.state.borrow_mut();
        if state.closed {
            return Ok(None);
        }
        let Some(tab) = state.tab.as_mut() else {
            link.store_snapshot(None);
            return Ok(None);
        };
        let orientation = orientation_of(tab);
        let effects = tab.apply(action, now, &date)?;
        (effects, tab.snapshot(now), orientation)
    };
    link.store_snapshot(Some(snapshot.clone()));
    let run = PlayRun {
        link,
        action,
        orientation,
        now,
    };
    run_effects(&run, effects, cx);
    Ok(Some(snapshot))
}

struct PlayRun<'a> {
    link: &'a PlayLink,
    action: &'a PlayAction,
    orientation: Orientation,
    now: Timestamp,
}

fn run_effects(run: &PlayRun<'_>, effects: PlayEffects, cx: &mut App) {
    if let Some(settings) = effects.settings {
        run.link
            .workspace
            .update(cx, |workspace, cx| {
                super::save_settings(workspace, settings, cx);
            })
            .unwrap_or(());
    }
    if let Some(game) = effects.close_game {
        let stopped = run.link.runtime.close_game(game);
        run.link.remember_closing(stopped, cx);
    }
    if let Some(tree) = effects.hand_over {
        let selected = matches!(run.action, PlayAction::Analyse);
        run.link
            .workspace
            .update(cx, |workspace, cx| {
                workspace.play_hand_over(
                    PlayHandOver {
                        anchor: run.link.tab_id,
                        tree,
                        orientation: run.orientation,
                        selected,
                    },
                    cx,
                );
            })
            .unwrap_or(());
    }
    if let Some(start) = effects.start {
        spawn_start(run.link, start, run.now, cx);
    }
    if action_changes_session(run.action) {
        run.link
            .workspace
            .update(cx, |workspace, cx| {
                workspace.after_play_changed(cx);
            })
            .unwrap_or(());
    }
}

fn action_changes_session(action: &PlayAction) -> bool {
    !matches!(
        action,
        PlayAction::EditSetup(_) | PlayAction::Flip | PlayAction::Tick
    )
}

fn spawn_start(link: &PlayLink, start: PlayStart, now: Timestamp, cx: &mut App) {
    let request = PlayRequest {
        setup: start.setup,
        cancel: start.cancel,
        now,
    };
    let future = link.runtime.start(request);
    let session = start.session;
    let job_link = link.clone();
    let workspace = link.workspace.clone();
    cx.spawn(async move |cx| {
        let result = future.await;
        match workspace.upgrade() {
            Some(_) => {
                workspace
                    .update(cx, |workspace, cx| {
                        workspace.complete_play_start(
                            PlayCompletion {
                                link: job_link.clone(),
                                session,
                                result,
                            },
                            cx,
                        );
                    })
                    .unwrap_or(());
            }
            None => {
                if let Ok(started) = result {
                    let _ = job_link.runtime.close_game(started.game).await;
                }
            }
        }
    })
    .detach();
}
