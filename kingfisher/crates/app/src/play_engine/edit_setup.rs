//! The editable setup form built from remembered settings and edited by fields.

use super::create_start;
use super::describe_clock::format_seconds;
use super::describe_form::{
    BookForm, ClockForm, ClockMode, PlayerForm, SetupEdit, SetupForm, SideForm, SideSlot,
    StartForm, StartKind, StrengthForm, StrengthKind,
};
use super::describe_setup::{GameSetup, StartChoice};
use super::error::SetupError;
use super::remember_settings::{
    BookSettings, ClockSetting, PlaySettings, PlayerSetting, SideSettings, StrengthSetting,
};
use super::run_clock::Millis;
use crate::run_engine::EngineBinary;

impl Default for SetupForm {
    fn default() -> Self {
        Self::from_settings(&PlaySettings::default())
    }
}

impl SetupForm {
    /// Builds an editable form from remembered settings.
    pub fn from_settings(settings: &PlaySettings) -> Self {
        Self {
            colours: settings.colours,
            first: side_from_settings(&settings.first),
            second: side_from_settings(&settings.second),
            start: start_from_settings(&settings.start),
            book: book_from_settings(&settings.book),
        }
    }

    /// Applies one field edit.
    pub fn apply(&mut self, edit: SetupEdit) {
        match edit {
            SetupEdit::SetColours(colours) => self.colours = colours,
            SetupEdit::SetSideName(slot, name) => self.side_mut(slot).name = name,
            SetupEdit::UsePerson(slot) => self.side_mut(slot).player = PlayerForm::Person,
            SetupEdit::UseEngine { side, binary } => self.use_engine(side, binary),
            SetupEdit::SetStrengthKind(slot, kind) => self.set_strength_kind(slot, kind),
            SetupEdit::SetStrengthValue(slot, value) => self.set_strength_value(slot, value),
            SetupEdit::SetClockMode(slot, mode) => self.set_clock_mode(slot, mode),
            SetupEdit::SetClockInitial(slot, value) => self.set_clock_initial(slot, value),
            SetupEdit::SetClockIncrement(slot, value) => self.set_clock_increment(slot, value),
            SetupEdit::SetStartKind(kind) => self.set_start_kind(kind),
            SetupEdit::SetFen(text) => {
                if let StartForm::Fen(current) = &mut self.start {
                    *current = text;
                }
            }
            SetupEdit::SetBookEnabled(enabled) => self.set_book_enabled(enabled),
            SetupEdit::SetBookPath(path) => {
                if let BookForm::Enabled { path: current, .. } = &mut self.book {
                    *current = path;
                }
            }
            SetupEdit::SetBookMaxPlies(value) => {
                if let BookForm::Enabled { max_plies, .. } = &mut self.book {
                    *max_plies = value;
                }
            }
        }
    }

    /// Every wrong field of the form, in display order.
    pub fn problems(&self) -> Vec<SetupError> {
        super::validate_form::form_problems(self)
    }

    /// Builds the game setup or returns every wrong field.
    ///
    /// # Errors
    ///
    /// Returns all field problems when any value is missing or wrong.
    pub fn setup(&self, date: String) -> Result<GameSetup, Vec<SetupError>> {
        super::validate_form::form_setup(self, date)
    }

    /// The remembered settings when every field is valid.
    pub fn settings(&self) -> Option<PlaySettings> {
        super::validate_form::form_settings(self)
    }

    /// The side form an edit slot refers to.
    pub fn side(&self, slot: SideSlot) -> &SideForm {
        match slot {
            SideSlot::First => &self.first,
            SideSlot::Second => &self.second,
        }
    }

    fn side_mut(&mut self, slot: SideSlot) -> &mut SideForm {
        match slot {
            SideSlot::First => &mut self.first,
            SideSlot::Second => &mut self.second,
        }
    }

    fn use_engine(&mut self, slot: SideSlot, binary: Option<EngineBinary>) {
        let side = self.side_mut(slot);
        if let PlayerForm::Engine {
            binary: current,
            options,
            ..
        } = &mut side.player
        {
            if *current != binary {
                *current = binary;
                options.clear();
            }
            return;
        }
        side.player = PlayerForm::Engine {
            binary,
            options: Vec::new(),
            strength: StrengthForm::default(),
        };
    }

    fn set_strength_kind(&mut self, slot: SideSlot, kind: StrengthKind) {
        let PlayerForm::Engine { strength, .. } = &mut self.side_mut(slot).player else {
            return;
        };
        strength.kind = kind;
        if kind != StrengthKind::TimeControl && strength.value.trim().is_empty() {
            strength.value = default_strength_value(kind).into();
        }
    }

    fn set_strength_value(&mut self, slot: SideSlot, value: String) {
        if let PlayerForm::Engine { strength, .. } = &mut self.side_mut(slot).player {
            strength.value = value;
        }
    }

    fn set_clock_mode(&mut self, slot: SideSlot, mode: ClockMode) {
        let clock = &mut self.side_mut(slot).clock;
        match mode {
            ClockMode::Unlimited => *clock = ClockForm::Unlimited,
            ClockMode::Timed if matches!(clock, ClockForm::Unlimited) => {
                *clock = default_timed_form();
            }
            ClockMode::Timed => {}
        }
    }

    fn set_clock_initial(&mut self, slot: SideSlot, value: String) {
        if let ClockForm::Timed {
            initial_seconds, ..
        } = &mut self.side_mut(slot).clock
        {
            *initial_seconds = value;
        }
    }

    fn set_clock_increment(&mut self, slot: SideSlot, value: String) {
        if let ClockForm::Timed {
            increment_seconds, ..
        } = &mut self.side_mut(slot).clock
        {
            *increment_seconds = value;
        }
    }

    fn set_start_kind(&mut self, kind: StartKind) {
        self.start = match (kind, &self.start) {
            (StartKind::Fen, StartForm::Fen(_)) => return,
            (StartKind::Fen, _) => StartForm::Fen(String::new()),
            (StartKind::Standard, _) => StartForm::Standard,
            (StartKind::OpeningBook, _) => StartForm::OpeningBook,
        };
    }

    fn set_book_enabled(&mut self, enabled: bool) {
        match (enabled, &self.book) {
            (false, _) => self.book = BookForm::Disabled,
            (true, BookForm::Enabled { .. }) => {}
            (true, BookForm::Disabled) => {
                self.book = BookForm::Enabled {
                    path: String::new(),
                    max_plies: "40".into(),
                };
            }
        }
    }
}

pub(super) fn default_timed_form() -> ClockForm {
    match ClockSetting::default() {
        ClockSetting::Timed {
            initial_millis,
            increment_millis,
        } => ClockForm::Timed {
            initial_seconds: format_seconds(Millis(initial_millis)),
            increment_seconds: format_seconds(Millis(increment_millis)),
        },
        ClockSetting::Unlimited => ClockForm::Unlimited,
    }
}

fn default_strength_value(kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl | StrengthKind::Depth => "24",
        StrengthKind::Nodes => "1000000",
        StrengthKind::MoveTime => "1000",
    }
}

fn side_from_settings(settings: &SideSettings) -> SideForm {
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
            value: millis.to_string(),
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
            initial_seconds: format_seconds(Millis(initial_millis)),
            increment_seconds: format_seconds(Millis(increment_millis)),
        },
    }
}

fn start_from_settings(start: &StartChoice) -> StartForm {
    match start {
        StartChoice::Standard => StartForm::Standard,
        StartChoice::Fen(text) => StartForm::Fen(text.clone()),
        StartChoice::Chess960(number) => {
            StartForm::Fen(create_start::chess960_fen(*number).unwrap_or_default())
        }
        StartChoice::OpeningBook => StartForm::OpeningBook,
    }
}

fn book_from_settings(book: &BookSettings) -> BookForm {
    match book {
        BookSettings::Disabled => BookForm::Disabled,
        BookSettings::Enabled { path, max_plies } => BookForm::Enabled {
            path: path.to_string_lossy().into_owned(),
            max_plies: max_plies.to_string(),
        },
    }
}
