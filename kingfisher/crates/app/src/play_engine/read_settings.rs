//! Shows remembered settings as texts of the setup form.

use super::create_start;
use super::describe_clock::format_minutes;
use super::describe_form::{
    BookForm, ClockForm, PlayerForm, SideForm, StartForm, StrengthForm, StrengthKind,
};
use super::describe_setup::StartChoice;
use super::remember_settings::{
    BookSettings, ClockSetting, PlayerSetting, SideSettings, StrengthSetting,
};
use super::run_clock::Millis;

pub(super) fn side_from_settings(settings: &SideSettings) -> SideForm {
    SideForm {
        name: settings.name.clone(),
        player: match &settings.player {
            PlayerSetting::Human => PlayerForm::Person,
            PlayerSetting::Engine {
                binary,
                options,
                strength,
            } => PlayerForm::Engine {
                binary: Some(binary.clone()),
                options: options.clone(),
                strength: strength_form(*strength),
            },
        },
        clock: clock_from_settings(settings.clock),
    }
}

fn strength_form(strength: StrengthSetting) -> StrengthForm {
    match strength {
        StrengthSetting::TimeControl => StrengthForm {
            kind: StrengthKind::TimeControl,
            value: String::new(),
        },
        StrengthSetting::Depth(depth) => StrengthForm {
            kind: StrengthKind::Depth,
            value: depth.to_string(),
        },
        StrengthSetting::Nodes(nodes) => StrengthForm {
            kind: StrengthKind::Nodes,
            value: nodes.to_string(),
        },
        StrengthSetting::MoveTimeMillis(millis) => StrengthForm {
            kind: StrengthKind::MoveTime,
            value: super::describe_clock::format_seconds(Millis(millis)),
        },
    }
}

fn clock_from_settings(clock: ClockSetting) -> ClockForm {
    match clock {
        ClockSetting::Unlimited => ClockForm::Unlimited,
        ClockSetting::Timed {
            initial_millis,
            increment_millis,
        } => ClockForm::Timed {
            initial_minutes: format_minutes(Millis(initial_millis)),
            increment_seconds: super::describe_clock::format_seconds(Millis(increment_millis)),
        },
    }
}

pub(super) fn start_from_settings(start: &StartChoice) -> StartForm {
    match start {
        StartChoice::Standard => StartForm::Standard,
        StartChoice::Fen(text) => StartForm::Fen(text.clone()),
        StartChoice::Chess960(number) => {
            StartForm::Fen(create_start::chess960_fen(*number).unwrap_or_default())
        }
        StartChoice::OpeningBook => StartForm::OpeningBook,
    }
}

pub(super) fn book_from_settings(book: &BookSettings) -> BookForm {
    match book {
        BookSettings::Disabled => BookForm::Disabled,
        BookSettings::Enabled { path, max_plies } => BookForm::Enabled {
            path: path.to_string_lossy().into_owned(),
            max_plies: max_plies.to_string(),
        },
    }
}
