//! Maps start failures to the setup field the user can fix.

use shakmaty::Color;

use super::describe_form::{PlayerForm, SetupForm, SideForm};
use super::describe_game::BookFault;
use super::describe_setup::ColourChoice;
use super::error::{PlayError, SetupField, SetupProblem};
use crate::run_engine::{EngineBinary, EngineError};

/// Why a start attempt failed and which field is responsible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartFailure {
    /// Field on the setup form that gets the message.
    pub field: SetupField,
    /// The failure itself.
    pub reason: StartFailureReason,
}

/// A failure while starting a game that can be shown at a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFailureReason {
    /// A setup rule was broken.
    Setup(SetupProblem),
    /// The opening book could not be read.
    Book(BookFault),
    /// An engine could not be started.
    Engine {
        /// Side whose engine failed to start.
        side: Color,
        /// The engine failure.
        error: EngineError,
    },
    /// Starting the game failed unexpectedly.
    StartFailed,
}

/// Maps a start error to the field where the user can fix it.
pub(super) fn start_failure(error: PlayError, form: &SetupForm) -> Option<StartFailure> {
    match error {
        PlayError::Setup(error) => Some(StartFailure {
            field: error.field,
            reason: StartFailureReason::Setup(error.problem),
        }),
        PlayError::Book(error) => Some(StartFailure {
            field: SetupField::OpeningBook,
            reason: StartFailureReason::Book(BookFault::from(error)),
        }),
        PlayError::EngineStart { side, source } => Some(StartFailure {
            field: engine_field(form, side, &source),
            reason: StartFailureReason::Engine {
                side,
                error: source,
            },
        }),
        PlayError::StartFailed => Some(StartFailure {
            field: SetupField::FirstPlayer,
            reason: StartFailureReason::StartFailed,
        }),
        _ => None,
    }
}

fn engine_field(form: &SetupForm, side: Color, error: &EngineError) -> SetupField {
    match form.colours {
        ColourChoice::FirstWhite => side_field(side == Color::White),
        ColourChoice::FirstBlack => side_field(side == Color::Black),
        ColourChoice::Random => match error {
            EngineError::NotFound(path) | EngineError::NotExecutable(path) => {
                let binary = EngineBinary::new(path.clone());
                if side_matches(&form.first, &binary) {
                    SetupField::FirstPlayer
                } else if side_matches(&form.second, &binary) {
                    SetupField::SecondPlayer
                } else {
                    SetupField::FirstPlayer
                }
            }
            _ => SetupField::FirstPlayer,
        },
    }
}

fn side_matches(side: &SideForm, binary: &EngineBinary) -> bool {
    matches!(
        &side.player,
        PlayerForm::Engine {
            binary: Some(chosen),
            ..
        } if chosen == binary
    )
}

fn side_field(first: bool) -> SetupField {
    if first {
        SetupField::FirstPlayer
    } else {
        SetupField::SecondPlayer
    }
}
