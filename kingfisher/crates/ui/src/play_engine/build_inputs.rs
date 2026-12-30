//! Text input entities and their synchronization with the setup form.

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use kingfisher_app::play_engine::{
    BookForm, ClockForm, PlayerForm, SetupEdit, SetupForm, SideSlot, StartForm,
};

use super::PlayEngineView;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

/// Identifies one text field of the setup form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FieldInput {
    /// Name of the first side.
    FirstName,
    /// Strength value of the first engine.
    FirstStrength,
    /// Base time of the first clock in seconds.
    FirstClockInitial,
    /// Increment of the first clock in seconds.
    FirstClockIncrement,
    /// Name of the second side.
    SecondName,
    /// Strength value of the second engine.
    SecondStrength,
    /// Base time of the second clock in seconds.
    SecondClockInitial,
    /// Increment of the second clock in seconds.
    SecondClockIncrement,
    /// FEN text.
    Fen,
    /// Opening book path.
    BookPath,
    /// Maximum opening book plies.
    BookMaxPlies,
}

/// All text inputs of the setup form.
pub(super) struct SetupInputs {
    pub(super) first_name: Entity<TextInputView>,
    pub(super) first_strength: Entity<TextInputView>,
    pub(super) first_clock_initial: Entity<TextInputView>,
    pub(super) first_clock_increment: Entity<TextInputView>,
    pub(super) second_name: Entity<TextInputView>,
    pub(super) second_strength: Entity<TextInputView>,
    pub(super) second_clock_initial: Entity<TextInputView>,
    pub(super) second_clock_increment: Entity<TextInputView>,
    pub(super) fen: Entity<TextInputView>,
    pub(super) book_path: Entity<TextInputView>,
    pub(super) book_max_plies: Entity<TextInputView>,
}

impl SetupInputs {
    pub(super) fn text(&self, field: FieldInput, cx: &App) -> String {
        self.input(field).read(cx).text()
    }

    fn input(&self, field: FieldInput) -> &Entity<TextInputView> {
        match field {
            FieldInput::FirstName => &self.first_name,
            FieldInput::FirstStrength => &self.first_strength,
            FieldInput::FirstClockInitial => &self.first_clock_initial,
            FieldInput::FirstClockIncrement => &self.first_clock_increment,
            FieldInput::SecondName => &self.second_name,
            FieldInput::SecondStrength => &self.second_strength,
            FieldInput::SecondClockInitial => &self.second_clock_initial,
            FieldInput::SecondClockIncrement => &self.second_clock_increment,
            FieldInput::Fen => &self.fen,
            FieldInput::BookPath => &self.book_path,
            FieldInput::BookMaxPlies => &self.book_max_plies,
        }
    }

    fn entries(&self) -> [(FieldInput, &Entity<TextInputView>); 11] {
        [
            (FieldInput::FirstName, &self.first_name),
            (FieldInput::FirstStrength, &self.first_strength),
            (FieldInput::FirstClockInitial, &self.first_clock_initial),
            (FieldInput::FirstClockIncrement, &self.first_clock_increment),
            (FieldInput::SecondName, &self.second_name),
            (FieldInput::SecondStrength, &self.second_strength),
            (FieldInput::SecondClockInitial, &self.second_clock_initial),
            (
                FieldInput::SecondClockIncrement,
                &self.second_clock_increment,
            ),
            (FieldInput::Fen, &self.fen),
            (FieldInput::BookPath, &self.book_path),
            (FieldInput::BookMaxPlies, &self.book_max_plies),
        ]
    }
}

/// Builds all setup text inputs and wires their change handlers.
pub(super) fn build_inputs(
    cx: &mut Context<PlayEngineView>,
    weak: &WeakEntity<PlayEngineView>,
) -> SetupInputs {
    let language = Language::current(cx);
    let mut make = |field: FieldInput, placeholder: &'static str, label: &'static str| {
        make_input(cx, weak.clone(), field, placeholder, label)
    };
    SetupInputs {
        first_name: make(
            FieldInput::FirstName,
            tr!(language, "play.setup.name.placeholder"),
            tr!(language, "play.setup.first_name"),
        ),
        first_strength: make(
            FieldInput::FirstStrength,
            tr!(language, "play.setup.strength.value_placeholder"),
            tr!(language, "play.setup.first_strength"),
        ),
        first_clock_initial: make(
            FieldInput::FirstClockInitial,
            tr!(language, "play.setup.clock.seconds_placeholder"),
            tr!(language, "play.setup.first_clock_initial"),
        ),
        first_clock_increment: make(
            FieldInput::FirstClockIncrement,
            tr!(language, "play.setup.clock.seconds_placeholder"),
            tr!(language, "play.setup.first_clock_increment"),
        ),
        second_name: make(
            FieldInput::SecondName,
            tr!(language, "play.setup.name.placeholder"),
            tr!(language, "play.setup.second_name"),
        ),
        second_strength: make(
            FieldInput::SecondStrength,
            tr!(language, "play.setup.strength.value_placeholder"),
            tr!(language, "play.setup.second_strength"),
        ),
        second_clock_initial: make(
            FieldInput::SecondClockInitial,
            tr!(language, "play.setup.clock.seconds_placeholder"),
            tr!(language, "play.setup.second_clock_initial"),
        ),
        second_clock_increment: make(
            FieldInput::SecondClockIncrement,
            tr!(language, "play.setup.clock.seconds_placeholder"),
            tr!(language, "play.setup.second_clock_increment"),
        ),
        fen: make(
            FieldInput::Fen,
            tr!(language, "play.setup.start.fen_placeholder"),
            tr!(language, "play.setup.start.fen_label"),
        ),
        book_path: make(
            FieldInput::BookPath,
            tr!(language, "play.setup.book.path_placeholder"),
            tr!(language, "play.setup.book.path_label"),
        ),
        book_max_plies: make(
            FieldInput::BookMaxPlies,
            tr!(language, "play.setup.book.max_plies_placeholder"),
            tr!(language, "play.setup.book.max_plies_label"),
        ),
    }
}

fn make_input(
    cx: &mut Context<PlayEngineView>,
    weak: WeakEntity<PlayEngineView>,
    field: FieldInput,
    placeholder: &'static str,
    label: &'static str,
) -> Entity<TextInputView> {
    cx.new(|cx| {
        TextInputView::new(cx, placeholder, label, false).on_change(move |_text, app| {
            let weak = weak.clone();
            app.defer(move |app| {
                if let Some(view) = weak.upgrade() {
                    view.update(app, |view, cx| {
                        let text = view.inputs.text(field, cx);
                        view.change_field(field, text, cx);
                    });
                }
            });
        })
    })
}

fn value_for(form: &SetupForm, field: FieldInput) -> String {
    match field {
        FieldInput::FirstName => form.first.name.clone(),
        FieldInput::FirstStrength => strength_value(form, SideSlot::First),
        FieldInput::FirstClockInitial => clock_initial(form, SideSlot::First),
        FieldInput::FirstClockIncrement => clock_increment(form, SideSlot::First),
        FieldInput::SecondName => form.second.name.clone(),
        FieldInput::SecondStrength => strength_value(form, SideSlot::Second),
        FieldInput::SecondClockInitial => clock_initial(form, SideSlot::Second),
        FieldInput::SecondClockIncrement => clock_increment(form, SideSlot::Second),
        FieldInput::Fen => match &form.start {
            StartForm::Fen(text) => text.clone(),
            StartForm::Standard | StartForm::OpeningBook => String::new(),
        },
        FieldInput::BookPath => match &form.book {
            BookForm::Enabled { path, .. } => path.clone(),
            BookForm::Disabled => String::new(),
        },
        FieldInput::BookMaxPlies => match &form.book {
            BookForm::Enabled { max_plies, .. } => max_plies.clone(),
            BookForm::Disabled => String::new(),
        },
    }
}

fn strength_value(form: &SetupForm, slot: SideSlot) -> String {
    match &form.side(slot).player {
        PlayerForm::Engine { strength, .. } => strength.value.clone(),
        PlayerForm::Person => String::new(),
    }
}

fn clock_initial(form: &SetupForm, slot: SideSlot) -> String {
    match &form.side(slot).clock {
        ClockForm::Timed {
            initial_seconds, ..
        } => initial_seconds.clone(),
        ClockForm::Unlimited => String::new(),
    }
}

fn clock_increment(form: &SetupForm, slot: SideSlot) -> String {
    match &form.side(slot).clock {
        ClockForm::Timed {
            increment_seconds, ..
        } => increment_seconds.clone(),
        ClockForm::Unlimited => String::new(),
    }
}

/// Copies the form values into the text inputs when they differ from outside edits.
pub(super) fn sync_inputs(view: &PlayEngineView, form: &SetupForm, cx: &mut App) {
    for (field, input) in view.inputs.entries() {
        let value = value_for(form, field);
        if input.read(cx).text() != value {
            input.update(cx, |input, cx| input.set_text(&value, cx));
        }
    }
}

/// The form edit a text field change produces.
pub(super) fn edit_for(field: FieldInput, text: String) -> SetupEdit {
    match field {
        FieldInput::FirstName => SetupEdit::SetSideName(SideSlot::First, text),
        FieldInput::FirstStrength => SetupEdit::SetStrengthValue(SideSlot::First, text),
        FieldInput::FirstClockInitial => SetupEdit::SetClockInitial(SideSlot::First, text),
        FieldInput::FirstClockIncrement => SetupEdit::SetClockIncrement(SideSlot::First, text),
        FieldInput::SecondName => SetupEdit::SetSideName(SideSlot::Second, text),
        FieldInput::SecondStrength => SetupEdit::SetStrengthValue(SideSlot::Second, text),
        FieldInput::SecondClockInitial => SetupEdit::SetClockInitial(SideSlot::Second, text),
        FieldInput::SecondClockIncrement => SetupEdit::SetClockIncrement(SideSlot::Second, text),
        FieldInput::Fen => SetupEdit::SetFen(text),
        FieldInput::BookPath => SetupEdit::SetBookPath(text),
        FieldInput::BookMaxPlies => SetupEdit::SetBookMaxPlies(text),
    }
}
