//! Changing the keys of commands: waiting for the new key, checking and keeping it.

use gpui::{App, Context, KeyBinding, KeyDownEvent, Window};
use kingfisher_app::remember_choice::ChoiceStore;

use super::Workspace;
use super::list_commands::{RunCommand, list_commands, window_commands};
use super::show_menus::show_menus;
use crate::assign_keys::{KeyAssignments, KeyChange, KeyChord, KeyRecording, check_key};
use crate::show_settings::all_commands;
use crate::translate_text::Language;

const KEYS_KEY: &str = "assign_keys";

/// Keys that are only held while another one is pressed.
const HELD_KEYS: [&str; 7] = [
    "shift", "control", "alt", "platform", "function", "capslock", "altgr",
];

/// The keys in use and the command waiting for a new one.
pub(super) struct KeySettings {
    assignments: KeyAssignments,
    pub(super) recording: Option<KeyRecording>,
}

impl KeySettings {
    /// Reads and applies the keys. The flag reports whether an invalid value was replaced.
    pub(super) fn load(store: &dyn ChoiceStore, cx: &mut App) -> (Self, bool) {
        let (assignments, replaced) = KeyAssignments::load(store);
        let settings = Self {
            assignments,
            recording: None,
        };
        settings.apply(cx);
        (settings, replaced)
    }

    /// Makes the window and all views use the keys. While a new key is awaited, the window
    /// has none, so that its own keys can be pressed too.
    fn apply(&self, cx: &mut App) {
        self.assignments.apply(cx);
        cx.clear_key_bindings();
        if self.recording.is_none() {
            bind_window_keys(cx);
        }
        show_menus(cx);
    }
}

fn bind_window_keys(cx: &mut App) {
    let is_mac = cx.platform_info().is_mac();
    let keys = KeyAssignments::current(cx);
    let commands = list_commands(Language::current(cx), is_mac);
    let bindings = commands.flat_map(|(command, named)| {
        let chords = keys.chords(named.command).into_iter();
        chords.map(move |chord| (chord.binding(is_mac), RunCommand(command)))
    });
    let bindings: Vec<_> = bindings
        .filter_map(|(key, action)| {
            KeyBinding::load(&key, Box::new(action), None, false, None, cx).ok()
        })
        .collect();
    cx.bind_keys(bindings);
}

impl Workspace {
    /// Carries out a change asked for on the settings page.
    pub(super) fn change_keys(&mut self, change: KeyChange, cx: &mut Context<Self>) {
        let keys = &mut self.settings.keys;
        keys.recording = None;
        match change {
            KeyChange::Record(command) => {
                keys.recording = Some(KeyRecording {
                    command,
                    refusal: None,
                });
            }
            KeyChange::Cancel => {}
            KeyChange::Restore(command) => keys.assignments.restore(command),
            KeyChange::Reset => keys.assignments = KeyAssignments::default(),
        }
        keys.apply(cx);
        if matches!(change, KeyChange::Restore(_) | KeyChange::Reset) {
            self.save_keys(cx);
        }
    }

    /// Stops waiting for a key when the settings page is left.
    pub(super) fn stop_recording(&mut self, cx: &mut App) {
        if self.settings.keys.recording.take().is_some() {
            self.settings.keys.apply(cx);
        }
    }

    /// Gives a pressed key to the command waiting for one. Returns false when none waits.
    pub(super) fn record_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(recording) = self.settings.keys.recording else {
            return false;
        };
        window.prevent_default();
        cx.stop_propagation();
        let pressed = &event.keystroke;
        if event.is_held || HELD_KEYS.contains(&pressed.key.as_str()) {
            return true;
        }
        if pressed.key == "escape" {
            self.stop_recording(cx);
        } else if let Some(chord) = KeyChord::from_pressed(pressed, cx.platform_info().is_mac()) {
            self.accept_key(recording, chord, cx);
        }
        self.sync_settings_page(cx);
        cx.refresh_windows();
        true
    }

    fn accept_key(&mut self, recording: KeyRecording, chord: KeyChord, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let window = window_commands(language, cx.platform_info().is_mac());
        let all = all_commands(window, language);
        let keys = &mut self.settings.keys;
        if let Err(refusal) = check_key(&keys.assignments, &all, recording.command, &chord) {
            keys.recording = Some(KeyRecording {
                refusal: Some(refusal),
                ..recording
            });
            return;
        }
        keys.assignments.assign(recording.command, chord);
        self.stop_recording(cx);
        self.save_keys(cx);
    }

    fn save_keys(&mut self, cx: &mut Context<Self>) {
        let assignments = self.settings.keys.assignments.clone();
        self.save_setting_in_order(KEYS_KEY, move |store| assignments.save(store), cx);
    }
}
