//! Sound rows supplied by the sound flow for the settings page.

use gpui::{App, Global};
use kingfisher_app::play_sound::{SoundCollection, SoundSettings};

use crate::describe_settings::{Choice, Control, Row, Section};
use crate::translate_text::{Language, tr};

/// Current sound settings, kept for the settings page.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundView(SoundSettings);

impl Global for SoundView {}

/// Installs the current sound settings for the settings page.
pub fn apply_sound_view(cx: &mut App, settings: SoundSettings) {
    cx.set_global(SoundView(settings));
}

/// The installed sound settings, or defaults before one is installed.
pub fn current_sound(cx: &App) -> SoundSettings {
    cx.try_global::<SoundView>()
        .map(|view| view.0.clone())
        .unwrap_or_default()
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

/// Builds the Sound section owned by the sound flow.
pub fn settings_section(cx: &App) -> Section {
    let language = Language::current(cx);
    let settings = current_sound(cx);
    let options = SoundCollection::ALL
        .into_iter()
        .map(|collection| Choice::new(collection.id(), collection_label(language, collection)))
        .collect();
    Section::new(
        "sound",
        tr!(language, "settings.section.sound"),
        tr!(language, "settings.section.sound.description"),
    )
    .words(&[
        "sound", "audio", "volume", "collection", "mute", "test", "ton", "lautstärke", "laut",
        "stumm", "klang",
    ])
    .row(
        Row::new(
            "sound-enabled",
            tr!(language, "settings.sound_enabled"),
            tr!(language, "settings.sound_enabled.description"),
            Control::Toggle {
                checked: settings.enabled(),
                action: "sound.enabled",
            },
        )
        .words(&["sound", "audio", "mute", "ton", "stumm"]),
    )
    .row(
        Row::new(
            "sound-volume",
            tr!(language, "settings.sound_volume"),
            tr!(language, "settings.sound_volume.description"),
            Control::Stepper {
                value: format!("{}%", (settings.volume() * 100.0).round() as i32),
                decrease: "sound.volume.decrease",
                increase: "sound.volume.increase",
            },
        )
        .words(&["volume", "loud", "lautstärke", "laut"]),
    )
    .row(
        Row::new(
            "sound-collection",
            tr!(language, "settings.sound_collection"),
            tr!(language, "settings.sound_collection.description"),
            Control::Choices {
                options,
                selected: Some(settings.collection_id().to_owned()),
                action: "sound.collection",
            },
        )
        .words(&[
            "collection", "sound", "sammlung", "klang", "piano", "standard",
        ]),
    )
    .row(
        Row::new(
            "sound-test",
            tr!(language, "settings.sound_test"),
            tr!(language, "settings.sound_test.description"),
            Control::Button {
                label: tr!(language, "settings.test").to_owned(),
                action: "sound.test",
            },
        )
        .words(&["test", "preview", "vorschau"]),
    )
}
