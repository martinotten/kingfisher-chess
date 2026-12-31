//! Describing the Files folder for the settings page.

use std::path::Path;

use crate::describe_settings::{Control, Row};
use crate::translate_text::{Language, tr};

/// One change of the folder the Files page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderChange {
    /// Ask for another folder.
    Choose,
    /// Back to the folder inside the profile.
    Reset,
}

/// The row that shows and changes the folder.
pub fn rows(folder: &Path, language: Language) -> Vec<Row<FolderChange>> {
    vec![Row::new(
        "files-folder",
        tr!(language, "settings.files_folder"),
        tr!(language, "settings.files_folder.description"),
        Control::Button {
            value: folder.display().to_string(),
            label: tr!(language, "settings.change"),
            change: FolderChange::Choose,
        },
    )]
}
