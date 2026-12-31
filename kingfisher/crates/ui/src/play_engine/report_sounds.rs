//! Finding moves, starts and ends of games that should be heard.

use kingfisher_app::play_engine::{GameSnapshot, GameState, PlayScreen, PlaySnapshot};

use super::PlayEvent;

fn game_of(snapshot: &PlaySnapshot) -> Option<&GameSnapshot> {
    match &snapshot.screen {
        PlayScreen::Game(game) => Some(game),
        PlayScreen::Setup(_) | PlayScreen::Starting => None,
    }
}

/// What became audible between two snapshots.
pub(super) fn sound_events(previous: Option<&PlaySnapshot>, next: &PlaySnapshot) -> Vec<PlayEvent> {
    let mut events = Vec::new();
    let Some(next_game) = game_of(next) else {
        return events;
    };
    let Some(previous) = previous else {
        return events;
    };
    let previous_game = game_of(previous);
    if !matches!(previous.screen, PlayScreen::Game(_)) || previous.session != next.session {
        events.push(PlayEvent::GameStarted);
        return events;
    }
    let Some(previous_game) = previous_game else {
        return events;
    };
    if previous_game.moves.len() < next_game.moves.len() {
        for added in next_game.moves.iter().skip(previous_game.moves.len()) {
            events.push(PlayEvent::MovePlayed {
                san: added.san.clone(),
            });
        }
    }
    if matches!(next_game.state, GameState::Over(_))
        && !matches!(previous_game.state, GameState::Over(_))
    {
        events.push(PlayEvent::GameEnded);
    }
    events
}
