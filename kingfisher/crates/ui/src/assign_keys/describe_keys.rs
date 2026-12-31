//! The rows of the settings page that show and change keys.

use gpui::App;

use super::{KeyAssignments, KeyCommand, KeyRefusal, NamedCommand};
use crate::describe_settings::{Action, Control, Row};
use crate::translate_text::{Language, shortcut_modifier, tr, tr_args};

/// A change a person asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyChange {
    /// Take the next pressed key for this command.
    Record(KeyCommand),
    /// Stop waiting for a key.
    Cancel,
    /// Give this command its default keys back.
    Restore(KeyCommand),
    /// Give every command its default keys back.
    Reset,
}

/// The command waiting for its new key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyRecording {
    /// The command.
    pub command: KeyCommand,
    /// Why the last pressed key was not accepted.
    pub refusal: Option<KeyRefusal>,
}

/// The row of one command. `area` is the translated name of the view it belongs to.
pub fn key_row(
    entry: NamedCommand,
    area: &'static str,
    recording: Option<KeyRecording>,
    cx: &App,
) -> Row<KeyChange> {
    let language = Language::current(cx);
    let command = entry.command;
    let recording = recording.filter(|recording| recording.command == command);
    let control = if command.is_fixed() {
        Control::Text(command.label(cx))
    } else if let Some(recording) = recording {
        Control::Buttons {
            value: recording_text(recording.refusal, cx),
            buttons: vec![Action {
                id: "change",
                label: tr!(language, "common.cancel"),
                change: KeyChange::Cancel,
            }],
        }
    } else {
        Control::Buttons {
            value: shown_keys(command, cx),
            buttons: buttons(command, language, cx),
        }
    };
    Row::new(format!("key-{}", command.id()), entry.name, area, control)
}

fn shown_keys(command: KeyCommand, cx: &App) -> String {
    let keys = command.label(cx);
    if keys.is_empty() {
        tr!(Language::current(cx), "settings.keys.none").to_owned()
    } else {
        keys
    }
}

fn buttons(command: KeyCommand, language: Language, cx: &App) -> Vec<Action<KeyChange>> {
    let restore = Action {
        id: "restore",
        label: tr!(language, "settings.keys.restore"),
        change: KeyChange::Restore(command),
    };
    let change = Action {
        id: "change",
        label: tr!(language, "settings.change"),
        change: KeyChange::Record(command),
    };
    let changed = KeyAssignments::current(cx).is_changed(command);
    changed
        .then_some(restore)
        .into_iter()
        .chain([change])
        .collect()
}

fn recording_text(refusal: Option<KeyRefusal>, cx: &App) -> String {
    let language = Language::current(cx);
    match refusal {
        None => tr!(language, "settings.keys.press").to_owned(),
        Some(KeyRefusal::Reserved) => tr!(language, "settings.keys.reserved").to_owned(),
        Some(KeyRefusal::NeedsModifier) => {
            let main = shortcut_modifier(language, cx.platform_info().is_mac());
            tr_args!(language, "settings.keys.needs_modifier", "key" => main)
        }
        Some(KeyRefusal::Taken(name)) => {
            tr_args!(language, "settings.keys.taken", "name" => name)
        }
    }
}
