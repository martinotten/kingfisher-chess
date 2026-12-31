//! Which keys a command may get.

use super::{KeyAssignments, KeyChord, KeyCommand, NamedCommand, WINDOW_AREA};

/// Keys that work controls everywhere: they press buttons, leave dialogs and move the focus.
const CONTROL_KEYS: [&str; 5] = ["escape", "enter", "space", "tab", "contextmenu"];

/// Keys that edit text when held together with the main modifier.
const TEXT_KEYS: [&str; 11] = [
    "a",
    "c",
    "v",
    "x",
    "z",
    "left",
    "right",
    "up",
    "down",
    "delete",
    "backspace",
];

/// Why a key cannot start a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRefusal {
    /// The key works controls or changes tabs.
    Reserved,
    /// A command that works everywhere would take the key away from typing.
    NeedsModifier,
    /// Another command has the key; its translated name.
    Taken(&'static str),
}

/// Whether `command` may get `chord` among `all` commands.
///
/// # Errors
///
/// Returns why it may not.
pub fn check_key(
    keys: &KeyAssignments,
    all: &[NamedCommand],
    command: KeyCommand,
    chord: &KeyChord,
) -> Result<(), KeyRefusal> {
    if CONTROL_KEYS.contains(&chord.key.as_str()) || changes_tab(chord) {
        return Err(KeyRefusal::Reserved);
    }
    let everywhere = command.area == WINDOW_AREA;
    if everywhere && !chord.main && !chord.is_function_key() {
        return Err(KeyRefusal::NeedsModifier);
    }
    if everywhere && edits_text(chord) {
        return Err(KeyRefusal::Reserved);
    }
    let shares_view =
        |other: KeyCommand| everywhere || other.area == command.area || other.area == WINDOW_AREA;
    let mut others = all
        .iter()
        .filter(|other| other.command.id() != command.id());
    let taken =
        others.find(|other| shares_view(other.command) && keys.starts(other.command, chord));
    taken.map_or(Ok(()), |other| Err(KeyRefusal::Taken(other.name)))
}

/// The numbers go to a tab when held with the main modifier or Alt.
fn changes_tab(chord: &KeyChord) -> bool {
    let number = matches!(chord.key.as_bytes(), [b'1'..=b'9']);
    number && !chord.shift && (chord.main || chord.alt)
}

fn edits_text(chord: &KeyChord) -> bool {
    let again = chord.key == "z";
    chord.main && !chord.alt && (!chord.shift || again) && TEXT_KEYS.contains(&chord.key.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn named(area: &'static str, slug: &'static str, keys: &'static str) -> NamedCommand {
        NamedCommand {
            name: slug,
            command: KeyCommand { area, slug, keys },
        }
    }

    const NEW: NamedCommand = named(WINDOW_AREA, "new", "Main+N");
    const FLIP: NamedCommand = named("game", "flip", "F");
    const NEXT: NamedCommand = named("puzzles", "next", "N");
    const ALL: [NamedCommand; 3] = [NEW, FLIP, NEXT];

    fn check(command: NamedCommand, chord: &str) -> Result<(), KeyRefusal> {
        let chord = KeyChord::parse(chord).expect("chord");
        check_key(&KeyAssignments::default(), &ALL, command.command, &chord)
    }

    #[test]
    fn keys_of_controls_tabs_and_text_stay_as_they_are() {
        for command in ALL {
            for key in [
                "Escape",
                "Shift+Enter",
                "Main+Space",
                "Menu",
                "Main+3",
                "Alt+9",
            ] {
                assert_eq!(check(command, key), Err(KeyRefusal::Reserved), "{key}");
            }
        }
        for key in ["Main+V", "Main+Shift+Z", "Main+Left"] {
            assert_eq!(check(NEW, key), Err(KeyRefusal::Reserved), "{key}");
            assert_eq!(check(FLIP, key), Ok(()), "{key}");
        }
        for key in ["Main+0", "Main+Shift+3", "Main+Shift+V", "Main+Alt+C"] {
            assert_eq!(check(NEW, key), Ok(()), "{key}");
        }
        assert_eq!(check(FLIP, "3"), Ok(()));
    }

    #[test]
    fn a_command_that_works_everywhere_leaves_typing_alone() {
        for key in ["K", "Shift+K", "Alt+K", "Home"] {
            assert_eq!(check(NEW, key), Err(KeyRefusal::NeedsModifier), "{key}");
            assert_eq!(check(FLIP, key), Ok(()), "{key}");
        }
        assert_eq!(check(NEW, "F5"), Ok(()));
        assert_eq!(check(NEW, "Main+K"), Ok(()));
    }

    #[test]
    fn a_key_is_taken_only_by_a_command_of_the_same_view() {
        assert_eq!(check(FLIP, "Main+N"), Err(KeyRefusal::Taken("new")));
        assert_eq!(check(NEXT, "F"), Ok(()), "another view");
        assert_eq!(check(FLIP, "F"), Ok(()), "its own key");
        let mut keys = KeyAssignments::default();
        let chosen = KeyChord::parse("Main+K").expect("chord");
        keys.assign(NEXT.command, chosen.clone());
        assert_eq!(
            check_key(&keys, &ALL, NEW.command, &chosen),
            Err(KeyRefusal::Taken("next"))
        );
        let freed = KeyChord::parse("N").expect("chord");
        let other = named("puzzles", "hint", "H");
        assert_eq!(check_key(&keys, &ALL, other.command, &freed), Ok(()));
    }
}
