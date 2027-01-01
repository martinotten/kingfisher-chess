//! Describing the sound settings for the settings page.

use kingfisher_app::play_sound::{SoundCollection, SoundSettings, Volume};

use crate::describe_settings::{Choice, Control, Row};
use crate::translate_text::{Language, format_percent, tr};

/// One change of the sound settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundChange {
    /// Sound on or off.
    Enabled(bool),
    /// Loudness.
    Volume(Volume),
    /// Which clips are played.
    Collection(SoundCollection),
    /// Play one move now; nothing is remembered.
    Test,
    /// Back to the defaults.
    Reset,
}

/// The rows that change sound.
pub fn rows(settings: &SoundSettings, language: Language) -> Vec<Row<SoundChange>> {
    vec![
        Row::new(
            "sound",
            tr!(language, "settings.sound_enabled"),
            tr!(language, "settings.sound_enabled.description"),
            Control::Toggle {
                on: settings.enabled(),
                change: SoundChange::Enabled(!settings.enabled()),
            },
        ),
        Row::new(
            "volume",
            tr!(language, "settings.sound_volume"),
            tr!(language, "settings.sound_volume.description"),
            Control::Stepper {
                value: format_percent(language, settings.volume().percent().into()),
                decrease: settings.volume().quieter().map(SoundChange::Volume),
                increase: settings.volume().louder().map(SoundChange::Volume),
            },
        ),
        Row::new(
            "sound-collection",
            tr!(language, "settings.sound_collection"),
            tr!(language, "settings.sound_collection.description"),
            collection_choices(settings.collection(), language),
        ),
        Row::new(
            "sound-test",
            tr!(language, "settings.sound_test"),
            tr!(language, "settings.sound_test.description"),
            Control::button(
                String::new(),
                tr!(language, "settings.test"),
                SoundChange::Test,
            ),
        ),
    ]
}

fn collection_choices(current: SoundCollection, language: Language) -> Control<SoundChange> {
    let choices = SoundCollection::ALL.map(|collection| Choice {
        id: collection.id(),
        label: collection_label(language, collection),
        selected: collection == current,
        change: SoundChange::Collection(collection),
    });
    Control::Choices(Vec::from(choices))
}

fn collection_label(language: Language, collection: SoundCollection) -> &'static str {
    match collection {
        SoundCollection::Futuristic => tr!(language, "settings.sound.collection.futuristic"),
        SoundCollection::Lisp => tr!(language, "settings.sound.collection.lisp"),
        SoundCollection::Nes => tr!(language, "settings.sound.collection.nes"),
        SoundCollection::Piano => tr!(language, "settings.sound.collection.piano"),
        SoundCollection::Robot => tr!(language, "settings.sound.collection.robot"),
        SoundCollection::Sfx => tr!(language, "settings.sound.collection.sfx"),
        SoundCollection::Standard => tr!(language, "settings.sound.collection.standard"),
        SoundCollection::Woodland => tr!(language, "settings.sound.collection.woodland"),
    }
}
