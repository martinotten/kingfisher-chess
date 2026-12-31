//! Files section rows supplied by the saving flow.

use gpui::{App, Global};
use kingfisher_app::save_game::AutoSaveSetting;

use crate::describe_settings::{Control, Row, Section};
use crate::translate_text::{Language, tr};

/// Current auto-save setting, kept for the settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoSaveView(pub bool);

impl Global for AutoSaveView {}

/// Installs the current auto-save setting for the settings page.
pub fn apply_auto_save_view(cx: &mut App, setting: AutoSaveSetting) {
    cx.set_global(AutoSaveView(setting.enabled));
}

/// Reads the current auto-save setting installed globally.
pub fn current_auto_save(cx: &App) -> bool {
    cx.try_global::<AutoSaveView>()
        .map(|view| view.0)
        .unwrap_or_else(|| AutoSaveSetting::default().enabled)
}

/// Builds the auto-save row owned by the saving flow.
pub fn settings_section(cx: &App) -> Section {
    let language = Language::current(cx);
    Section::new(
        "files",
        tr!(language, "settings.section.files"),
        tr!(language, "settings.section.files.description"),
    )
    .words(&["save", "saving", "speichern", "automatisch"])
    .row(
        Row::new(
            "auto-save",
            tr!(language, "settings.auto_save"),
            tr!(language, "settings.auto_save.description"),
            Control::Toggle {
                checked: current_auto_save(cx),
                action: "files.auto_save",
            },
        )
        .words(&["auto", "save", "speichern", "automatisch"]),
    )
}
