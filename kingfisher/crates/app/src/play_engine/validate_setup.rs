//! Validating every field of a game setup before anything starts.

use super::run_clock::{ChessClock, Millis, TimeControl, Timestamp};
use kingfisher_domain::game_tree::StartPosition;
use shakmaty::Color;

use crate::run_engine::OptionValue;

use super::create_start;
use super::describe_setup::{
    BookFormat, EnginePlayer, GameSetup, SidePlayer, SideSetup, StartChoice, Strength,
};
use super::error::{SetupError, SetupField, SetupProblem};

/// Checks all fields of `setup`, naming the first wrong one.
pub(super) fn validate_setup(setup: &GameSetup) -> Result<(), SetupError> {
    validate_side(SetupField::FirstPlayer, &setup.first)?;
    validate_side(SetupField::SecondPlayer, &setup.second)?;
    validate_clock(SetupField::FirstClock, &setup.first.clock)?;
    validate_clock(SetupField::SecondClock, &setup.second.clock)?;
    validate_start(setup)?;
    validate_book(setup)?;
    validate_date(&setup.date)?;
    validate_strength_clocks(setup)?;
    Ok(())
}

/// Checks one field of `setup` on its own.
pub(super) fn validate_setup_field(
    setup: &GameSetup,
    field: SetupField,
) -> Result<(), SetupError> {
    match field {
        SetupField::FirstPlayer => validate_side(SetupField::FirstPlayer, &setup.first),
        SetupField::SecondPlayer => validate_side(SetupField::SecondPlayer, &setup.second),
        SetupField::FirstClock => validate_clock_field(setup, SetupField::FirstClock),
        SetupField::SecondClock => validate_clock_field(setup, SetupField::SecondClock),
        SetupField::StartPosition => validate_start(setup),
        SetupField::OpeningBook => validate_book(setup),
        SetupField::Date => validate_date(&setup.date),
    }
}

fn validate_clock_field(setup: &GameSetup, field: SetupField) -> Result<(), SetupError> {
    let (clock, other) = match field {
        SetupField::FirstClock => (&setup.first.clock, &setup.second.player),
        _ => (&setup.second.clock, &setup.first.player),
    };
    validate_clock(field, clock)?;
    let owner = match field {
        SetupField::FirstClock => &setup.first.player,
        _ => &setup.second.player,
    };
    if matches!(clock, TimeControl::Unlimited) && (needs_clocks(owner) || needs_clocks(other)) {
        return Err(clock_needed(field));
    }
    Ok(())
}

fn validate_side(field: SetupField, side: &SideSetup) -> Result<(), SetupError> {
    validate_name(field, &side.name)?;
    match &side.player {
        SidePlayer::Person => Ok(()),
        SidePlayer::Engine(engine) => validate_engine(field, engine),
    }
}

fn validate_name(field: SetupField, name: &str) -> Result<(), SetupError> {
    if name.trim().is_empty() {
        return Err(SetupError::new(field, SetupProblem::EmptyName));
    }
    if name.chars().count() > 256 {
        return Err(SetupError::new(field, SetupProblem::NameTooLong));
    }
    if name.chars().any(char::is_control) {
        return Err(SetupError::new(field, SetupProblem::ControlCharacter));
    }
    Ok(())
}

fn validate_engine(field: SetupField, engine: &EnginePlayer) -> Result<(), SetupError> {
    if engine.binary.path.as_os_str().is_empty() {
        return Err(SetupError::new(field, SetupProblem::EmptyEnginePath));
    }
    if !engine.options.iter().all(option_value_safe) {
        return Err(SetupError::new(field, SetupProblem::InvalidOption));
    }
    match engine.strength {
        Strength::TimeControl => Ok(()),
        Strength::Depth(depth) if depth > 0 => Ok(()),
        Strength::Nodes(nodes) if nodes > 0 => Ok(()),
        Strength::MoveTime(Millis(millis)) if millis > 0 => Ok(()),
        _ => Err(SetupError::new(field, SetupProblem::ZeroStrength)),
    }
}

pub(super) fn option_value_safe(value: &OptionValue) -> bool {
    let name = value.name();
    if name.trim().is_empty() || name.contains(['\n', '\r']) {
        return false;
    }
    match value {
        OptionValue::Combo { value, .. } | OptionValue::String { value, .. } => {
            !value.contains(['\n', '\r'])
        }
        OptionValue::Check { .. } | OptionValue::Spin { .. } | OptionValue::Button { .. } => true,
    }
}

pub(super) fn validate_clock(field: SetupField, control: &TimeControl) -> Result<(), SetupError> {
    validate_control(control)
        .map_err(|problem| SetupError::new(field, SetupProblem::InvalidClock(problem)))
}

pub(super) fn validate_control(control: &TimeControl) -> Result<(), super::run_clock::ClockError> {
    ChessClock::start(
        control.clone(),
        TimeControl::Unlimited,
        Color::White,
        Timestamp(0),
    )
    .map(|_| ())
}

fn validate_start(setup: &GameSetup) -> Result<(), SetupError> {
    match &setup.start {
        StartChoice::Standard => Ok(()),
        StartChoice::Fen(text) => StartPosition::from_fen(text)
            .map(|_| ())
            .map_err(Into::into),
        StartChoice::Chess960(number) => create_start::chess960_fen(*number).map(|_| ()),
        StartChoice::OpeningBook => validate_book_start(setup),
    }
}

fn validate_book_start(setup: &GameSetup) -> Result<(), SetupError> {
    let Some(book) = &setup.book else {
        return Err(SetupError::new(
            SetupField::OpeningBook,
            SetupProblem::MissingOpeningBook,
        ));
    };
    match book.format() {
        Some(BookFormat::Pgn | BookFormat::Epd) => Ok(()),
        Some(BookFormat::Polyglot) | None => Err(SetupError::new(
            SetupField::StartPosition,
            SetupProblem::BookDoesNotDefineStart,
        )),
    }
}

fn validate_book(setup: &GameSetup) -> Result<(), SetupError> {
    let Some(book) = &setup.book else {
        return Ok(());
    };
    if book.path.as_os_str().is_empty() {
        return Err(SetupError::new(
            SetupField::OpeningBook,
            SetupProblem::EmptyBookPath,
        ));
    }
    let Some(format) = book.format() else {
        return Err(SetupError::new(
            SetupField::OpeningBook,
            SetupProblem::UnsupportedBookFormat,
        ));
    };
    if book.max_plies == 0 {
        return Err(SetupError::new(
            SetupField::OpeningBook,
            SetupProblem::ZeroMaxPlies,
        ));
    }
    let start_only = matches!(format, BookFormat::Pgn | BookFormat::Epd);
    let uses_book_start = setup.start == StartChoice::OpeningBook;
    if start_only && !uses_book_start {
        return Err(SetupError::new(
            SetupField::OpeningBook,
            SetupProblem::BookIsStartOnly,
        ));
    }
    Ok(())
}

fn validate_date(date: &str) -> Result<(), SetupError> {
    if date.trim().is_empty() {
        return Err(SetupError::new(SetupField::Date, SetupProblem::EmptyDate));
    }
    if date.chars().any(char::is_control) {
        return Err(SetupError::new(
            SetupField::Date,
            SetupProblem::ControlCharacter,
        ));
    }
    Ok(())
}

fn validate_strength_clocks(setup: &GameSetup) -> Result<(), SetupError> {
    let needs_clocks = needs_clocks(&setup.first.player) || needs_clocks(&setup.second.player);
    if !needs_clocks {
        return Ok(());
    }
    if matches!(setup.first.clock, TimeControl::Unlimited) {
        return Err(clock_needed(SetupField::FirstClock));
    }
    if matches!(setup.second.clock, TimeControl::Unlimited) {
        return Err(clock_needed(SetupField::SecondClock));
    }
    Ok(())
}

fn needs_clocks(player: &SidePlayer) -> bool {
    matches!(
        player,
        SidePlayer::Engine(EnginePlayer {
            strength: Strength::TimeControl,
            ..
        })
    )
}

fn clock_needed(field: SetupField) -> SetupError {
    SetupError::new(field, SetupProblem::ClockRequiredForTimeControl)
}
