//! Describing automatic saving for the settings page.

use kingfisher_app::save_game::AutoSaveSetting;

use crate::describe_settings::{Control, Row};
use crate::translate_text::{Language, tr};

/// The row that turns automatic saving on or off.
pub fn rows(setting: AutoSaveSetting, language: Language) -> Vec<Row<AutoSaveSetting>> {
    vec![Row::new(
        "auto-save",
        tr!(language, "settings.auto_save"),
        tr!(language, "settings.auto_save.description"),
        Control::Toggle {
            on: setting.enabled,
            change: AutoSaveSetting {
                enabled: !setting.enabled,
            },
        },
    )]
}
