//! The keys a person chose, kept apart from the defaults.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{App, Global};
use kingfisher_app::remember_choice::{Choice, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use super::{KeyChord, KeyCommand};

/// Key of all assignments in the store of choices.
pub const ASSIGNED_KEYS_KEY: &str = "assign_keys.keys";

/// The keys a person chose. A command without an entry keeps its defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeyAssignments {
    chosen: Arc<BTreeMap<String, KeyChord>>,
}

impl Global for KeyAssignments {}

fn stored() -> Choice<KeyAssignments> {
    Choice::new(ASSIGNED_KEYS_KEY, |_| true)
}

impl KeyAssignments {
    /// Reads the assignments. The flag reports whether an invalid value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        stored().read(store)
    }

    /// Stores the assignments.
    ///
    /// # Errors
    ///
    /// Returns the store error.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        stored().write(store, self)
    }

    /// Makes all views use these assignments.
    pub fn apply(&self, cx: &mut App) {
        cx.set_global(self.clone());
    }

    /// The assignments all views use.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_default()
    }

    /// The keys that start a command.
    pub fn chords(&self, command: KeyCommand) -> Vec<KeyChord> {
        match self.chosen.get(&command.id()) {
            Some(chord) => vec![chord.clone()],
            None => KeyChord::parse_all(command.keys),
        }
    }

    /// Whether a key starts a command.
    pub fn starts(&self, command: KeyCommand, chord: &KeyChord) -> bool {
        self.chords(command).contains(chord)
    }

    /// Whether the person changed the key of a command.
    pub fn is_changed(&self, command: KeyCommand) -> bool {
        self.chosen.contains_key(&command.id())
    }

    /// Gives a command one key instead of all it had.
    pub fn assign(&mut self, command: KeyCommand, chord: KeyChord) {
        let chosen = Arc::make_mut(&mut self.chosen);
        if KeyChord::parse_all(command.keys) == [chord.clone()] {
            chosen.remove(&command.id());
        } else {
            chosen.insert(command.id(), chord);
        }
    }

    /// Gives a command its default keys back.
    pub fn restore(&mut self, command: KeyCommand) {
        Arc::make_mut(&mut self.chosen).remove(&command.id());
    }
}

#[cfg(test)]
mod tests {
    use kingfisher_app::remember_choice::MemoryStore;

    use super::*;

    const UNDO: KeyCommand = KeyCommand {
        area: "game",
        slug: "undo",
        keys: "Main+Z",
    };
    const START: KeyCommand = KeyCommand {
        area: "game",
        slug: "start",
        keys: "Home, Shift+Up",
    };

    fn chord(text: &str) -> KeyChord {
        KeyChord::parse(text).expect("chord")
    }

    #[test]
    fn a_chosen_key_replaces_all_defaults_until_it_is_restored() {
        let mut keys = KeyAssignments::default();
        assert!(keys.starts(START, &chord("Home")) && keys.starts(START, &chord("Shift+Up")));
        keys.assign(START, chord("G"));
        assert!(keys.is_changed(START) && !keys.is_changed(UNDO));
        assert!(keys.starts(START, &chord("G")));
        assert!(!keys.starts(START, &chord("Home")) && !keys.starts(START, &chord("Shift+Up")));
        assert!(keys.starts(UNDO, &chord("Main+Z")));
        keys.restore(START);
        assert_eq!(keys, KeyAssignments::default());
    }

    #[test]
    fn choosing_the_default_again_is_no_change() {
        let mut keys = KeyAssignments::default();
        keys.assign(UNDO, chord("U"));
        keys.assign(UNDO, chord("Main+Z"));
        assert!(!keys.is_changed(UNDO));
        // One of two defaults alone is a choice of its own.
        keys.assign(START, chord("Home"));
        assert!(keys.is_changed(START));
    }

    #[test]
    fn assignments_survive_a_restart_and_unreadable_ones_fall_back() {
        let store = MemoryStore::new();
        let mut keys = KeyAssignments::default();
        assert_eq!(KeyAssignments::load(&store), (keys.clone(), false));
        keys.assign(UNDO, chord("Main+Shift+,"));
        keys.save(&store).expect("saved");
        assert_eq!(
            store.read(ASSIGNED_KEYS_KEY).as_deref(),
            Some(r#"{"game.undo":"Main+Shift+,"}"#)
        );
        assert_eq!(KeyAssignments::load(&store), (keys, false));
        let broken = r#"{"game.undo":"Hyper+Q"}"#;
        store.write(ASSIGNED_KEYS_KEY, broken).expect("written");
        assert_eq!(
            KeyAssignments::load(&store),
            (KeyAssignments::default(), true)
        );
    }
}
