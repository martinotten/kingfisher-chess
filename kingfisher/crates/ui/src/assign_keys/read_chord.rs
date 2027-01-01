//! One key together with the modifiers held down.

use gpui::Keystroke;
use serde::{Deserialize, Serialize};

use crate::translate_text::{Language, shift_name, shortcut_modifier};

/// Names of the keys that are longer than their GPUI names in capitals.
const KEY_NAMES: [(&str, &str); 15] = [
    ("left", "Left"),
    ("right", "Right"),
    ("up", "Up"),
    ("down", "Down"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "PageUp"),
    ("pagedown", "PageDown"),
    ("delete", "Delete"),
    ("backspace", "Backspace"),
    ("insert", "Insert"),
    ("escape", "Escape"),
    ("enter", "Enter"),
    ("space", "Space"),
    ("contextmenu", "Menu"),
];

/// One key together with the modifiers held down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KeyChord {
    /// GPUI name of the key in small letters.
    pub(super) key: String,
    /// Cmd on a Mac, Ctrl elsewhere.
    pub(super) main: bool,
    pub(super) alt: bool,
    pub(super) shift: bool,
}

/// A stored text that names no key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the text names no key")]
pub struct ChordError;

impl TryFrom<String> for KeyChord {
    type Error = ChordError;

    fn try_from(text: String) -> Result<Self, ChordError> {
        Self::parse(&text).ok_or(ChordError)
    }
}

impl From<KeyChord> for String {
    fn from(chord: KeyChord) -> Self {
        chord.name("Main", "Shift")
    }
}

impl KeyChord {
    /// Reads `Main+Shift+K`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut chord = Self {
            key: String::new(),
            main: false,
            alt: false,
            shift: false,
        };
        let mut rest = text;
        loop {
            if let Some(after) = rest.strip_prefix("Main+") {
                chord.main = true;
                rest = after;
            } else if let Some(after) = rest.strip_prefix("Alt+") {
                chord.alt = true;
                rest = after;
            } else if let Some(after) = rest.strip_prefix("Shift+") {
                chord.shift = true;
                rest = after;
            } else {
                break;
            }
        }
        let known = KEY_NAMES.iter().find(|(_, name)| *name == rest);
        chord.key = match known {
            Some((key, _)) => (*key).to_owned(),
            None if rest.chars().count() == 1 || function_key(rest) => rest.to_lowercase(),
            None => return None,
        };
        Some(chord)
    }

    /// Reads all default keys of a command.
    pub(super) fn parse_all(keys: &str) -> Vec<Self> {
        keys.split(", ").filter_map(Self::parse).collect()
    }

    /// The key a person pressed. Fn, and Ctrl on a Mac, belong to the system.
    pub fn from_pressed(pressed: &Keystroke, is_mac: bool) -> Option<Self> {
        let modifiers = pressed.modifiers;
        let (main, foreign) = if is_mac {
            (modifiers.platform, modifiers.control)
        } else {
            (modifiers.control, modifiers.platform)
        };
        if foreign || modifiers.function {
            return None;
        }
        Some(Self {
            key: pressed.key.to_lowercase(),
            main,
            alt: modifiers.alt,
            shift: modifiers.shift,
        })
    }

    /// The chord as a person reads it.
    pub fn label(&self, language: Language, is_mac: bool) -> String {
        self.name(shortcut_modifier(language, is_mac), shift_name(language))
    }

    /// The chord in the notation of GPUI key bindings.
    pub fn binding(&self, is_mac: bool) -> String {
        let held = [
            (self.main, if is_mac { "cmd-" } else { "ctrl-" }),
            (self.alt, "alt-"),
            (self.shift, "shift-"),
        ];
        let held = held.iter().filter(|(held, _)| *held);
        held.map(|(_, name)| *name)
            .chain([self.key.as_str()])
            .collect()
    }

    pub(super) fn is_function_key(&self) -> bool {
        function_key(&self.key)
    }

    fn name(&self, main: &str, shift: &str) -> String {
        let known = KEY_NAMES.iter().find(|(key, _)| *key == self.key);
        let key = known.map_or_else(|| self.key.to_uppercase(), |(_, name)| (*name).to_owned());
        let held = [(self.main, main), (self.alt, "Alt"), (self.shift, shift)];
        let held = held.iter().filter(|(held, _)| *held);
        let mut parts: Vec<&str> = held.map(|(_, name)| *name).collect();
        parts.push(&key);
        parts.join("+")
    }
}

/// F1 to F24, in capital or small letters.
fn function_key(name: &str) -> bool {
    let number = name.strip_prefix(['F', 'f']);
    let number = number.and_then(|number| number.parse::<u8>().ok());
    number.is_some_and(|number| (1..=24).contains(&number))
}

#[cfg(test)]
mod tests {
    use gpui::Modifiers;

    use super::*;

    fn pressed(key: &str, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.to_owned(),
            key_char: None,
        }
    }

    #[test]
    fn every_name_is_read_back_as_the_same_key() {
        let names = KEY_NAMES.iter().map(|(_, name)| *name);
        for key in names.chain(["K", "7", ",", "+", "-", "Ä", "F1", "F24"]) {
            for held in ["", "Main+", "Alt+", "Shift+", "Main+Alt+Shift+"] {
                let text = format!("{held}{key}");
                let chord = KeyChord::parse(&text).unwrap_or_else(|| panic!("{text}"));
                assert_eq!(String::from(chord), text);
            }
        }
        for text in ["", "Main+", "Foo", "F0", "F25", "FF", "Ctrl+K"] {
            assert_eq!(KeyChord::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_label_names_the_modifier_of_the_system_and_a_binding_its_gpui_name() {
        let chord = KeyChord::parse("Main+Alt+Shift+PageUp").expect("chord");
        let label = |language, mac| chord.label(language, mac);
        assert_eq!(label(Language::English, false), "Ctrl+Alt+Shift+PageUp");
        assert_eq!(label(Language::German, false), "Strg+Alt+Umschalt+PageUp");
        assert_eq!(label(Language::French, false), "Ctrl+Alt+Maj+PageUp");
        assert_eq!(label(Language::Spanish, true), "Cmd+Alt+Mayús+PageUp");
        assert_eq!(label(Language::English, true), "Cmd+Alt+Shift+PageUp");
        assert_eq!(chord.binding(false), "ctrl-alt-shift-pageup");
        assert_eq!(chord.binding(true), "cmd-alt-shift-pageup");
        assert_eq!(KeyChord::parse("F2").expect("key").binding(true), "f2");
    }

    #[test]
    fn a_pressed_key_counts_only_with_the_modifiers_of_the_system() {
        let none = Modifiers::default();
        let control = Modifiers {
            control: true,
            ..none
        };
        let platform = Modifiers {
            platform: true,
            ..none
        };
        let function = Modifiers {
            function: true,
            ..none
        };
        let read = |modifiers, mac| {
            KeyChord::from_pressed(&pressed("K", modifiers), mac).map(String::from)
        };
        assert_eq!(read(none, false).as_deref(), Some("K"));
        assert_eq!(read(control, false).as_deref(), Some("Main+K"));
        assert_eq!(read(platform, true).as_deref(), Some("Main+K"));
        assert_eq!(read(platform, false), None);
        assert_eq!(read(control, true), None);
        assert_eq!(read(function, true), None);
        let both = Modifiers {
            alt: true,
            shift: true,
            ..none
        };
        assert_eq!(read(both, true).as_deref(), Some("Alt+Shift+K"));
    }

    #[test]
    fn several_defaults_are_all_read() {
        let texts = |keys| {
            let chords = KeyChord::parse_all(keys).into_iter();
            chords.map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(texts("Home, Shift+Up"), ["Home", "Shift+Up"]);
        assert_eq!(texts("Main+,"), ["Main+,"]);
        assert!(texts("").is_empty());
    }
}
