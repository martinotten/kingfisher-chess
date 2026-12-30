//! Converting the setup form to a game setup or remembered settings.

use std::path::PathBuf;

use super::describe_clock::{parse_minutes, parse_seconds};
use super::describe_form::{
    BookForm, ClockForm, PlayerForm, SetupForm, SideForm, SideSlot, StartForm, StrengthForm,
    StrengthKind,
};
use super::describe_setup::{
    BookSetup, EnginePlayer, GameSetup, SidePlayer, SideSetup, StartChoice, Strength,
};
use super::describe_snapshot::EngineChoice;
use super::error::{SetupError, SetupField, SetupProblem};
use super::remember_settings::{
    BookSettings, ClockSetting, PlaySettings, PlayerSetting, SideSettings, StrengthSetting,
};
use super::run_clock::{Millis, Period, TimeControl};
use crate::run_engine::EngineBinary;

const PLACEHOLDER_DATE: &str = "2000.01.01";

/// The form fields checked on the setup screen, in display order.
const FORM_FIELDS: [SetupField; 6] = [
    SetupField::FirstPlayer,
    SetupField::SecondPlayer,
    SetupField::FirstClock,
    SetupField::SecondClock,
    SetupField::StartPosition,
    SetupField::OpeningBook,
];

struct ParsedForm {
    setup: GameSetup,
    settings: PlaySettings,
    errors: Vec<SetupError>,
}

/// Every wrong field of the setup form.
pub(super) fn form_problems(form: &SetupForm, engines: Option<&[EngineChoice]>) -> Vec<SetupError> {
    let mut parsed = parse_form(form, engines);
    parsed.setup.date = PLACEHOLDER_DATE.into();
    collect_problems(&parsed, false)
}

/// Builds the game setup, returning every wrong field instead of starting.
pub(super) fn form_setup(
    form: &SetupForm,
    date: String,
    engines: Option<&[EngineChoice]>,
) -> Result<GameSetup, Vec<SetupError>> {
    let mut parsed = parse_form(form, engines);
    parsed.setup.date = date;
    let errors = collect_problems(&parsed, true);
    if errors.is_empty() {
        Ok(parsed.setup)
    } else {
        Err(errors)
    }
}

/// Builds the setup against installed engines and fills engine names.
pub(super) fn form_setup_for(
    form: &SetupForm,
    date: String,
    engines: &[EngineChoice],
) -> Result<GameSetup, Vec<SetupError>> {
    let mut setup = form_setup(form, date, Some(engines))?;
    fill_engine_names(&mut setup.first, form.side(SideSlot::First), engines);
    fill_engine_names(&mut setup.second, form.side(SideSlot::Second), engines);
    Ok(setup)
}

fn fill_engine_names(side: &mut SideSetup, form: &SideForm, engines: &[EngineChoice]) {
    if !side.name.trim().is_empty() {
        return;
    }
    let PlayerForm::Engine {
        binary: Some(binary),
        ..
    } = &form.player
    else {
        return;
    };
    if let Some(choice) = engines.iter().find(|choice| &choice.binary == binary) {
        let name = choice.name.trim();
        if !name.is_empty() {
            side.name = name.to_owned();
        } else if let Some(stem) = binary.path.file_name() {
            side.name = stem.to_string_lossy().into_owned();
        }
    }
}

/// The remembered settings, when every field is valid.
pub(super) fn form_settings(
    form: &SetupForm,
    engines: Option<&[EngineChoice]>,
) -> Option<PlaySettings> {
    let mut parsed = parse_form(form, engines);
    parsed.setup.date = PLACEHOLDER_DATE.into();
    collect_problems(&parsed, false)
        .is_empty()
        .then_some(parsed.settings)
}

fn collect_problems(parsed: &ParsedForm, include_date: bool) -> Vec<SetupError> {
    let mut problems = Vec::new();
    for field in FORM_FIELDS {
        if let Some(error) = parsed.errors.iter().find(|error| error.field == field) {
            problems.push(error.clone());
        } else if let Err(error) = parsed.setup.validate_field(field) {
            problems.push(error);
        }
    }
    if include_date && let Err(error) = parsed.setup.validate_field(SetupField::Date) {
        problems.push(error);
    }
    problems
}

fn parse_form(form: &SetupForm, engines: Option<&[EngineChoice]>) -> ParsedForm {
    let mut errors = Vec::new();
    let (first, first_settings) = parse_side(form, SideSlot::First, engines, &mut errors);
    let (second, second_settings) = parse_side(form, SideSlot::Second, engines, &mut errors);
    let start = parse_start(&form.start);
    let (book, book_settings) = parse_book(&form.book, &mut errors);
    let setup = GameSetup {
        first,
        second,
        colours: form.colours,
        start: start.clone(),
        book,
        date: PLACEHOLDER_DATE.into(),
    };
    let settings = PlaySettings {
        colours: form.colours,
        first: first_settings,
        second: second_settings,
        start,
        book: book_settings,
    };
    ParsedForm {
        setup,
        settings,
        errors,
    }
}

fn parse_side(
    form: &SetupForm,
    slot: SideSlot,
    engines: Option<&[EngineChoice]>,
    errors: &mut Vec<SetupError>,
) -> (SideSetup, SideSettings) {
    let side = form.side(slot);
    let field = side_field(slot);
    let (player, setting) = parse_player(side, field, engines, errors);
    let (clock, clock_setting) = parse_clock(&side.clock, clock_field(slot), errors);
    (
        SideSetup {
            name: side.name.clone(),
            player,
            clock,
        },
        SideSettings {
            name: side.name.clone(),
            player: setting,
            clock: clock_setting,
        },
    )
}

fn parse_player(
    side: &SideForm,
    field: SetupField,
    engines: Option<&[EngineChoice]>,
    errors: &mut Vec<SetupError>,
) -> (SidePlayer, PlayerSetting) {
    let PlayerForm::Engine {
        binary,
        options,
        strength,
    } = &side.player
    else {
        return (SidePlayer::Person, PlayerSetting::Human);
    };
    match (binary, engines) {
        (None, _) => errors.push(SetupError::new(field, SetupProblem::EmptyEnginePath)),
        (Some(binary), Some(list)) if !list.iter().any(|choice| &choice.binary == binary) => {
            errors.push(SetupError::new(field, SetupProblem::EngineNotInstalled));
        }
        _ => {}
    }
    let binary = binary
        .clone()
        .unwrap_or_else(|| EngineBinary::new(PathBuf::new()));
    let (strength, setting) = match parse_strength(strength, field) {
        Ok((strength, setting)) => (strength, setting),
        Err(error) => {
            errors.push(error);
            (Strength::Depth(1), StrengthSetting::Depth(1))
        }
    };
    (
        SidePlayer::Engine(EnginePlayer {
            binary: binary.clone(),
            options: options.clone(),
            strength,
        }),
        PlayerSetting::Engine {
            binary,
            options: options.clone(),
            strength: setting,
        },
    )
}

fn parse_strength(
    form: &StrengthForm,
    field: SetupField,
) -> Result<(Strength, StrengthSetting), SetupError> {
    match form.kind {
        StrengthKind::TimeControl => Ok((Strength::TimeControl, StrengthSetting::TimeControl)),
        StrengthKind::Depth => {
            let value = parse_positive(&form.value, field)?;
            let depth = u32::try_from(value)
                .map_err(|_| SetupError::new(field, SetupProblem::NumberTooLarge))?;
            Ok((Strength::Depth(depth), StrengthSetting::Depth(depth)))
        }
        StrengthKind::Nodes => {
            let nodes = parse_positive(&form.value, field)?;
            Ok((Strength::Nodes(nodes), StrengthSetting::Nodes(nodes)))
        }
        StrengthKind::MoveTime => {
            let millis =
                parse_seconds(&form.value).map_err(|problem| SetupError::new(field, problem))?;
            if millis == Millis(0) {
                return Err(SetupError::new(field, SetupProblem::ZeroStrength));
            }
            Ok((
                Strength::MoveTime(millis),
                StrengthSetting::MoveTimeMillis(millis.0),
            ))
        }
    }
}

fn parse_positive(text: &str, field: SetupField) -> Result<u64, SetupError> {
    let value = parse_count(text).map_err(|problem| SetupError::new(field, problem))?;
    if value == 0 {
        return Err(SetupError::new(field, SetupProblem::ZeroStrength));
    }
    Ok(value)
}

fn parse_clock(
    form: &ClockForm,
    field: SetupField,
    errors: &mut Vec<SetupError>,
) -> (TimeControl, ClockSetting) {
    let ClockForm::Timed {
        initial_minutes,
        increment_seconds,
    } = form
    else {
        return (TimeControl::Unlimited, ClockSetting::Unlimited);
    };
    let initial = parse_minutes(initial_minutes);
    let increment = parse_seconds(increment_seconds);
    let (initial, increment) = match (initial, increment) {
        (Ok(initial), Ok(increment)) => (initial, increment),
        (Err(problem), _) | (_, Err(problem)) => {
            errors.push(SetupError::new(field, problem));
            (Millis(60_000), Millis(0))
        }
    };
    (
        TimeControl::Timed(vec![Period {
            moves: None,
            time: initial,
            increment,
        }]),
        ClockSetting::Timed {
            initial_millis: initial.0,
            increment_millis: increment.0,
        },
    )
}

fn parse_start(form: &StartForm) -> StartChoice {
    match form {
        StartForm::Standard => StartChoice::Standard,
        StartForm::Fen(text) => StartChoice::Fen(text.clone()),
        StartForm::OpeningBook => StartChoice::OpeningBook,
    }
}

fn parse_book(form: &BookForm, errors: &mut Vec<SetupError>) -> (Option<BookSetup>, BookSettings) {
    let BookForm::Enabled { path, max_plies } = form else {
        return (None, BookSettings::Disabled);
    };
    let max_plies = match parse_count(max_plies) {
        Ok(value) => u32::try_from(value).unwrap_or_else(|_| {
            errors.push(SetupError::new(
                SetupField::OpeningBook,
                SetupProblem::NumberTooLarge,
            ));
            40
        }),
        Err(problem) => {
            errors.push(SetupError::new(SetupField::OpeningBook, problem));
            40
        }
    };
    let path = PathBuf::from(path);
    (
        Some(BookSetup {
            path: path.clone(),
            max_plies,
        }),
        BookSettings::Enabled { path, max_plies },
    )
}

fn side_field(slot: SideSlot) -> SetupField {
    match slot {
        SideSlot::First => SetupField::FirstPlayer,
        SideSlot::Second => SetupField::SecondPlayer,
    }
}

fn clock_field(slot: SideSlot) -> SetupField {
    match slot {
        SideSlot::First => SetupField::FirstClock,
        SideSlot::Second => SetupField::SecondClock,
    }
}

/// Parses a non-negative whole number field.
pub(super) fn parse_count(text: &str) -> Result<u64, SetupProblem> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SetupProblem::NotANumber);
    }
    trimmed
        .parse::<u64>()
        .map_err(|_| SetupProblem::NumberTooLarge)
}
