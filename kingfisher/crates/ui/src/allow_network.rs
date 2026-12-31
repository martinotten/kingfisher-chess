//! Describing the network permission for the settings page.

use crate::describe_settings::{Control, Row};
use crate::translate_text::{Language, tr};

/// The row that allows or forbids network access.
pub fn rows(allowed: bool, language: Language) -> Vec<Row<bool>> {
    vec![Row::new(
        "network",
        tr!(language, "settings.network_access"),
        tr!(language, "settings.network_access.description"),
        Control::Toggle {
            on: allowed,
            change: !allowed,
        },
    )]
}
