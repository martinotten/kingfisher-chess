//! Finding moves, starts and ends of games that should be heard.

use kingfisher_app::play_engine::{GameSnapshot, GameState, PlayScreen, PlaySnapshot};

use super::PlayEvent;

fn game_of(snapshot: &PlaySnapshot) -> Option<&GameSnapshot> {
    match &snapshot.screen {
        PlayScreen::Game(game) => Some(game),
        PlayScreen::Setup(_) | PlayScreen::Starting => None,
    }
}

/// Whether the clock of a person is low. An engine needs no warning.
fn people_short_of_time(game: &GameSnapshot) -> bool {
    [
        (&game.white, &game.white_clock),
        (&game.black, &game.black_clock),
    ]
    .into_iter()
    .any(|(player, clock)| !player.engine && clock.as_ref().is_some_and(|clock| clock.low))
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
    if !people_short_of_time(previous_game) && people_short_of_time(next_game) {
        events.push(PlayEvent::ClockLow);
    }
    if matches!(next_game.state, GameState::Over(_))
        && !matches!(previous_game.state, GameState::Over(_))
    {
        events.push(PlayEvent::GameEnded);
    }
    events
}
