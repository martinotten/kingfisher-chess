//! Which key starts which command.
//!
//! Every flow names its commands and their default keys once, as [`KeyCommand`]s. What is shown,
//! what a pressed key does and what the person changed all follow from that one name.

mod check_key;
mod describe_keys;
mod read_chord;
mod store_assignments;

pub use self::check_key::{KeyRefusal, check_key};
pub use self::describe_keys::{KeyChange, KeyRecording, key_row};
pub use self::read_chord::KeyChord;
pub use self::store_assignments::{ASSIGNED_KEYS_KEY, KeyAssignments};

use gpui::{App, Keystroke};

use crate::translate_text::Language;

/// Area of the commands that work everywhere in the window.
pub const WINDOW_AREA: &str = "window";

/// A command a key can start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCommand {
    /// The flow whose view has to be shown, or [`WINDOW_AREA`].
    pub area: &'static str,
    /// Name of the command within its area. It is stored, so it must not change.
    pub slug: &'static str,
    /// Default keys such as `Main+Shift+Z` or `Home, Shift+Up`; empty when it has none.
    /// `Main` is Cmd on a Mac and Ctrl elsewhere.
    pub keys: &'static str,
}

impl KeyCommand {
    /// The stored name.
    pub fn id(self) -> String {
        format!("{}.{}", self.area, self.slug)
    }

    /// The keys that start this command now, as a person reads them.
    pub fn label(self, cx: &App) -> String {
        let is_mac = cx.platform_info().is_mac();
        let language = Language::current(cx);
        let chords = KeyAssignments::current(cx).chords(self);
        let labels = chords.iter().map(|chord| chord.label(language, is_mac));
        labels.collect::<Vec<_>>().join(", ")
    }

    /// Whether the key always stays the same, as Escape does.
    pub fn is_fixed(self) -> bool {
        self.keys == "Escape"
    }
}

/// A command with its translated name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedCommand {
    /// Translated visible name.
    pub name: &'static str,
    /// The command.
    pub command: KeyCommand,
}

/// The first of `commands` the pressed key starts.
pub fn pressed_command<T>(
    commands: impl IntoIterator<Item = (T, KeyCommand)>,
    pressed: &Keystroke,
    cx: &App,
) -> Option<T> {
    let chord = KeyChord::from_pressed(pressed, cx.platform_info().is_mac())?;
    let assignments = KeyAssignments::current(cx);
    commands
        .into_iter()
        .find(|(_, command)| assignments.starts(*command, &chord))
        .map(|(id, _)| id)
}
