//! Edits and conversions of the editable setup form.

use super::create_start;
use super::describe_clock::format_minutes;
use super::describe_form::{
    BookForm, ClockForm, ClockMode, ClockPreset, PlayerForm, SetupEdit, SetupForm, SideForm,
    SideSlot, StartForm, StartKind, StrengthForm, StrengthKind,
};
use super::describe_setup::{ColourChoice, GameSetup, StartChoice};
use super::describe_snapshot::EngineChoice;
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
            different_clocks: settings.first.clock != settings.second.clock,
        }
    }

    /// Uses the first installed engine as the default second player.
    pub fn with_installed_opponent(mut self, engines: &[EngineChoice]) -> Self {
        if let Some(engine) = engines.first()
            && matches!(self.second.player, PlayerForm::Person)
        {
            self.apply(SetupEdit::UseEngine {
                side: SideSlot::Second,
                binary: Some(engine.binary.clone()),
            });
        }
        self
    }

    /// Applies one field edit.
    pub fn apply(&mut self, edit: SetupEdit) {
        match edit {
            SetupEdit::SetColours(colours) => self.colours = colours,
            SetupEdit::SwapSides => self.swap_sides(),
            SetupEdit::SetSideName(slot, name) => self.side_mut(slot).name = name,
            SetupEdit::UsePerson(slot) => self.side_mut(slot).player = PlayerForm::Person,
            SetupEdit::UseEngine { side, binary } => self.use_engine(side, binary),
            SetupEdit::SetStrengthKind(slot, kind) => self.set_strength_kind(slot, kind),
            SetupEdit::SetStrengthValue(slot, value) => self.set_strength_value(slot, value),
            SetupEdit::SetClockMode(slot, mode) => self.set_clock_mode(slot, mode),
            SetupEdit::SetClockPreset { side, preset } => self.set_clock_preset(side, preset),
            SetupEdit::SetDifferentClocks(different) => self.set_different_clocks(different),
            SetupEdit::SetClockInitial(slot, value) => self.set_clock_initial(slot, value),
            SetupEdit::SetClockIncrement(slot, value) => self.set_clock_increment(slot, value),
            SetupEdit::SetStartKind(kind) => self.set_start_kind(kind),
            SetupEdit::SetFen(text) => {
                if let StartForm::Fen(current) = &mut self.start {
                    *current = text;
                }
            }
            SetupEdit::UseOpening(opening) => {
                self.start = StartForm::Fen(create_start::opening_start_fen(opening));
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

    /// Every wrong field of the form, ignoring currently installed engines.
    pub fn problems(&self) -> Vec<SetupError> {
        super::validate_form::form_problems(self, None)
    }

    /// Every wrong field including engines that are no longer installed.
    pub fn problems_with(&self, engines: &[EngineChoice]) -> Vec<SetupError> {
        super::validate_form::form_problems(self, Some(engines))
    }

    /// Builds the game setup or returns every wrong field.
    ///
    /// # Errors
    ///
    /// Returns all field problems when any value is missing or wrong.
    pub fn setup(&self, date: String) -> Result<GameSetup, Vec<SetupError>> {
        super::validate_form::form_setup(self, date, None)
    }

    /// Builds the game setup against the installed engines and fills empty
    /// engine names from the installed engine list.
    ///
    /// # Errors
    ///
    /// Returns all field problems including missing installed engines.
    pub fn setup_for(
        &self,
        date: String,
        engines: &[EngineChoice],
    ) -> Result<GameSetup, Vec<SetupError>> {
        super::validate_form::form_setup_for(self, date, engines)
    }

    /// The remembered settings when every field is valid.
    pub fn settings(&self) -> Option<PlaySettings> {
        super::validate_form::form_settings(self, None)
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

    fn swap_sides(&mut self) {
        match self.colours {
            ColourChoice::FirstWhite => self.colours = ColourChoice::FirstBlack,
            ColourChoice::FirstBlack => self.colours = ColourChoice::FirstWhite,
            ColourChoice::Random => {
                std::mem::swap(&mut self.first, &mut self.second);
            }
        }
    }

    fn use_engine(&mut self, slot: SideSlot, binary: Option<EngineBinary>) {
        let side = self.side_mut(slot);
        if let PlayerForm::Engine {
            binary: current,
            options,
            strength,
        } = &mut side.player
        {
            if *current != binary {
                *current = binary;
                options.clear();
                *strength = StrengthForm::for_clock(&side.clock);
            }
            return;
        }
        let strength = StrengthForm::for_clock(&side.clock);
        side.player = PlayerForm::Engine {
            binary,
            options: Vec::new(),
            strength,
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
        if !self.different_clocks {
            self.copy_first_clock();
            self.adjust_both_strengths();
        } else {
            self.adjust_engine_strength(slot);
        }
    }

    fn adjust_both_strengths(&mut self) {
        self.adjust_engine_strength(SideSlot::First);
        self.adjust_engine_strength(SideSlot::Second);
    }

    fn adjust_engine_strength(&mut self, slot: SideSlot) {
        let side = self.side_mut(slot);
        let PlayerForm::Engine { strength, .. } = &mut side.player else {
            return;
        };
        if strength.kind == StrengthKind::TimeControl && matches!(side.clock, ClockForm::Unlimited)
        {
            *strength = StrengthForm::for_clock(&side.clock);
        }
    }

    fn set_clock_preset(&mut self, slot: SideSlot, preset: Option<ClockPreset>) {
        let clock = match preset {
            None => ClockForm::Unlimited,
            Some(preset) => ClockForm::Timed {
                initial_minutes: preset.minutes().to_string(),
                increment_seconds: preset.increment_seconds().to_string(),
            },
        };
        if self.different_clocks {
            self.side_mut(slot).clock = clock;
            self.adjust_engine_strength(slot);
        } else {
            self.first.clock = clock.clone();
            self.second.clock = clock;
            self.adjust_both_strengths();
        }
    }

    fn set_clock_initial(&mut self, slot: SideSlot, value: String) {
        if self.different_clocks {
            set_initial_minutes(&mut self.side_mut(slot).clock, value);
        } else {
            set_initial_minutes(&mut self.first.clock, value.clone());
            set_initial_minutes(&mut self.second.clock, value);
        }
    }

    fn set_clock_increment(&mut self, slot: SideSlot, value: String) {
        if self.different_clocks {
            set_increment_seconds(&mut self.side_mut(slot).clock, value);
        } else {
            set_increment_seconds(&mut self.first.clock, value.clone());
            set_increment_seconds(&mut self.second.clock, value);
        }
    }

    fn set_different_clocks(&mut self, different: bool) {
        self.different_clocks = different;
        if !different {
            self.copy_first_clock();
            self.adjust_both_strengths();
        }
    }

    fn copy_first_clock(&mut self) {
        self.second.clock = self.first.clock.clone();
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

fn set_initial_minutes(clock: &mut ClockForm, value: String) {
    if let ClockForm::Timed {
        initial_minutes, ..
    } = clock
    {
        *initial_minutes = value;
    }
}

fn set_increment_seconds(clock: &mut ClockForm, value: String) {
    if let ClockForm::Timed {
        increment_seconds, ..
    } = clock
    {
        *increment_seconds = value;
    }
}

pub(super) fn default_timed_form() -> ClockForm {
    ClockForm::Timed {
        initial_minutes: "3".into(),
        increment_seconds: "2".into(),
    }
}

fn default_strength_value(kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl | StrengthKind::Depth => "24",
        StrengthKind::Nodes => "1000000",
        StrengthKind::MoveTime => "1",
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
